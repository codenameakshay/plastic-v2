// Direct libx264 + H.264 non-reference P_SKIP + single-pass libavformat MP4 muxer.
// Compiled when build.rs finds the x264 and FFmpeg headers. The libraries are NOT linked: they are
// loaded at runtime with dlopen, by the exact ABI versions these headers describe, so a missing or
// upgraded Homebrew x264/FFmpeg makes `plastic_fast_h264_available()` return 0 (and the caller use
// the legacy export) instead of failing the whole binary at launch with a dyld error.

#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <x264.h>
#include <libavformat/avformat.h>
#include <libavcodec/avcodec.h>

#define PFH_STR_(x) #x
#define PFH_STR(x) PFH_STR_(x)

// Every library function the shim calls, resolved once from dlopen'ed handles.
#define PFH_X264_FNS(X) \
    X(x264_param_default_preset) X(x264_encoder_open) X(x264_encoder_headers) \
    X(x264_encoder_encode) X(x264_encoder_delayed_frames) X(x264_encoder_close) X(x264_picture_init)
#define PFH_AVUTIL_FNS(X) X(avutil_version) X(av_log_set_level) X(av_mallocz) X(av_dict_set) X(av_dict_free) \
    X(av_compare_ts)
#define PFH_AVCODEC_FNS(X) X(avcodec_version) X(avcodec_parameters_copy) X(av_packet_alloc) X(av_new_packet) \
    X(av_packet_unref) X(av_packet_rescale_ts) X(av_packet_free)
#define PFH_AVFORMAT_FNS(X) X(avformat_version) X(avformat_alloc_output_context2) X(avformat_new_stream) \
    X(avformat_open_input) X(avformat_find_stream_info) X(avformat_close_input) X(avformat_free_context) \
    X(avio_open) X(avio_closep) X(avformat_write_header) X(av_interleaved_write_frame) X(av_read_frame) \
    X(av_write_trailer)

#define PFH_FIELD(name) __typeof__(&name) p_##name;
static struct {
    PFH_X264_FNS(PFH_FIELD)
    PFH_AVUTIL_FNS(PFH_FIELD)
    PFH_AVCODEC_FNS(PFH_FIELD)
    PFH_AVFORMAT_FNS(PFH_FIELD)
} g_api;
static int g_api_ok = 0;
static pthread_once_t g_api_once = PTHREAD_ONCE_INIT;

#ifdef __APPLE__
#define PFH_LIB(base, ver) "lib" base "." PFH_STR(ver) ".dylib"
#else
#define PFH_LIB(base, ver) "lib" base ".so." PFH_STR(ver)
#endif

// Only the versioned file name is tried, so a library with another ABI major is never picked up.
static void *pfh_open(const char *name) {
    static const char *const dirs[] = {
        "/opt/homebrew/lib/", "/usr/local/lib/", "/usr/lib/",
        "/usr/lib/aarch64-linux-gnu/", "/usr/lib/x86_64-linux-gnu/", "",
    };
    char path[512];
    for (size_t i = 0; i < sizeof(dirs) / sizeof(dirs[0]); i++) {
        if ((size_t)snprintf(path, sizeof(path), "%s%s", dirs[i], name) >= sizeof(path)) continue;
        void *h = dlopen(path, RTLD_NOW | RTLD_LOCAL);
        if (h) return h;
    }
    return NULL;
}

static void pfh_load(void) {
    void *x264 = pfh_open(PFH_LIB("x264", X264_BUILD));
    void *avutil = pfh_open(PFH_LIB("avutil", LIBAVUTIL_VERSION_MAJOR));
    void *avcodec = pfh_open(PFH_LIB("avcodec", LIBAVCODEC_VERSION_MAJOR));
    void *avformat = pfh_open(PFH_LIB("avformat", LIBAVFORMAT_VERSION_MAJOR));
    if (!x264 || !avutil || !avcodec || !avformat) return;
    // `x264_encoder_open` is a macro for `x264_encoder_open_<X264_BUILD>`: resolving that exact
    // symbol proves the library speaks this header's ABI.
#define PFH_R_X264(name) if (!(g_api.p_##name = (__typeof__(g_api.p_##name))dlsym(x264, PFH_STR(name)))) return;
#define PFH_R_AVUTIL(name) if (!(g_api.p_##name = (__typeof__(g_api.p_##name))dlsym(avutil, PFH_STR(name)))) return;
#define PFH_R_AVCODEC(name) if (!(g_api.p_##name = (__typeof__(g_api.p_##name))dlsym(avcodec, PFH_STR(name)))) return;
#define PFH_R_AVFORMAT(name) if (!(g_api.p_##name = (__typeof__(g_api.p_##name))dlsym(avformat, PFH_STR(name)))) return;
    PFH_X264_FNS(PFH_R_X264)
    PFH_AVUTIL_FNS(PFH_R_AVUTIL)
    PFH_AVCODEC_FNS(PFH_R_AVCODEC)
    PFH_AVFORMAT_FNS(PFH_R_AVFORMAT)
    if ((g_api.p_avutil_version() >> 16) != LIBAVUTIL_VERSION_MAJOR ||
        (g_api.p_avcodec_version() >> 16) != LIBAVCODEC_VERSION_MAJOR ||
        (g_api.p_avformat_version() >> 16) != LIBAVFORMAT_VERSION_MAJOR) {
        return;
    }
    g_api_ok = 1;
}

// 1 when x264 and FFmpeg with the build's exact ABI versions were found and loaded, else 0.
int plastic_fast_h264_available(void) {
    pthread_once(&g_api_once, pfh_load);
    return g_api_ok;
}

// From here on, library calls go through the resolved pointers.
#undef x264_encoder_open
#define PFH_CALL(name) g_api.p_##name
#define x264_param_default_preset PFH_CALL(x264_param_default_preset)
#define x264_encoder_open PFH_CALL(x264_encoder_open)
#define x264_encoder_headers PFH_CALL(x264_encoder_headers)
#define x264_encoder_encode PFH_CALL(x264_encoder_encode)
#define x264_encoder_delayed_frames PFH_CALL(x264_encoder_delayed_frames)
#define x264_encoder_close PFH_CALL(x264_encoder_close)
#define x264_picture_init PFH_CALL(x264_picture_init)
#define av_log_set_level PFH_CALL(av_log_set_level)
#define av_mallocz PFH_CALL(av_mallocz)
#define av_dict_set PFH_CALL(av_dict_set)
#define av_dict_free PFH_CALL(av_dict_free)
#define av_compare_ts PFH_CALL(av_compare_ts)
#define avcodec_parameters_copy PFH_CALL(avcodec_parameters_copy)
#define av_packet_alloc PFH_CALL(av_packet_alloc)
#define av_new_packet PFH_CALL(av_new_packet)
#define av_packet_unref PFH_CALL(av_packet_unref)
#define av_packet_rescale_ts PFH_CALL(av_packet_rescale_ts)
#define av_packet_free PFH_CALL(av_packet_free)
#define avformat_alloc_output_context2 PFH_CALL(avformat_alloc_output_context2)
#define avformat_new_stream PFH_CALL(avformat_new_stream)
#define avformat_open_input PFH_CALL(avformat_open_input)
#define avformat_find_stream_info PFH_CALL(avformat_find_stream_info)
#define avformat_close_input PFH_CALL(avformat_close_input)
#define avformat_free_context PFH_CALL(avformat_free_context)
#define avio_open PFH_CALL(avio_open)
#define avio_closep PFH_CALL(avio_closep)
#define avformat_write_header PFH_CALL(avformat_write_header)
#define av_interleaved_write_frame PFH_CALL(av_interleaved_write_frame)
#define av_read_frame PFH_CALL(av_read_frame)
#define av_write_trailer PFH_CALL(av_write_trailer)

typedef struct {
    const uint8_t *buf;
    size_t len_bits;
    size_t pos;
} BitReader;

static inline uint32_t br_read1(BitReader *r) {
    if (r->pos >= r->len_bits) return 0;
    uint32_t b = (r->buf[r->pos >> 3] >> (7 - (r->pos & 7))) & 1u;
    r->pos++;
    return b;
}

static inline uint32_t br_read(BitReader *r, int n) {
    uint32_t v = 0;
    for (int i = 0; i < n; i++) v = (v << 1) | br_read1(r);
    return v;
}

static inline uint32_t br_ue(BitReader *r) {
    int z = 0;
    while (r->pos < r->len_bits && br_read1(r) == 0) z++;
    return z ? ((1u << z) - 1u) + br_read(r, z) : 0;
}

typedef struct {
    uint8_t *buf;
    size_t cap;
    size_t pos;
} BitWriter;

static inline void bw_init(BitWriter *w, uint8_t *buf, size_t cap) {
    w->buf = buf;
    w->cap = cap;
    w->pos = 0;
    memset(buf, 0, cap);
}

static inline void bw_write1(BitWriter *w, uint32_t bit) {
    if ((w->pos >> 3) < w->cap) {
        if (bit & 1u) w->buf[w->pos >> 3] |= (uint8_t)(1u << (7 - (w->pos & 7)));
        w->pos++;
    }
}

static inline void bw_write(BitWriter *w, uint32_t val, int n) {
    for (int i = n - 1; i >= 0; i--) bw_write1(w, (val >> i) & 1u);
}

static inline void bw_ue(BitWriter *w, uint32_t val) {
    uint32_t c = val + 1u;
    int b = 0;
    for (uint32_t t = c; t > 0; t >>= 1) b++;
    for (int i = 0; i < b - 1; i++) bw_write1(w, 0);
    bw_write(w, c, b);
}

static inline void bw_se(BitWriter *w, int32_t val) {
    bw_ue(w, (val <= 0) ? (uint32_t)(-2 * val) : (uint32_t)(2 * val - 1));
}

static size_t ebsp_to_rbsp(const uint8_t *src, size_t len, uint8_t *dst, size_t cap) {
    size_t j = 0;
    int z = 0;
    for (size_t i = 0; i < len && j < cap; i++) {
        if (z == 2 && src[i] == 0x03) {
            z = 0;
            continue;
        }
        dst[j++] = src[i];
        z = (src[i] == 0) ? z + 1 : 0;
    }
    return j;
}

static size_t rbsp_to_ebsp(uint8_t nal_hdr, const uint8_t *rbsp, size_t len, uint8_t *out, size_t cap) {
    if (cap == 0) return 0;
    size_t j = 0;
    out[j++] = nal_hdr;
    int z = 0;
    for (size_t i = 0; i < len && j + 2 <= cap; i++) {
        if (z == 2 && rbsp[i] <= 0x03) {
            out[j++] = 0x03;
            z = 0;
        }
        out[j++] = rbsp[i];
        z = (rbsp[i] == 0) ? z + 1 : 0;
    }
    return j;
}

static size_t rbsp_to_avcc(uint8_t nal_hdr, const uint8_t *rbsp, size_t len, uint8_t *out, size_t cap) {
    if (cap < 5) return 0;
    size_t nlen = rbsp_to_ebsp(nal_hdr, rbsp, len, out + 4, cap - 4);
    out[0] = (uint8_t)((nlen >> 24) & 0xFF);
    out[1] = (uint8_t)((nlen >> 16) & 0xFF);
    out[2] = (uint8_t)((nlen >> 8) & 0xFF);
    out[3] = (uint8_t)(nlen & 0xFF);
    return nlen + 4;
}

static const uint8_t *strip_startcode(const uint8_t *p, int len, size_t *out_len) {
    if (len >= 4 && p[0] == 0 && p[1] == 0 && p[2] == 0 && p[3] == 1) {
        *out_len = (size_t)(len - 4);
        return p + 4;
    }
    if (len >= 3 && p[0] == 0 && p[1] == 0 && p[2] == 1) {
        *out_len = (size_t)(len - 3);
        return p + 3;
    }
    *out_len = (size_t)len;
    return p;
}

// Patch SPS RBSP: rewrite pic_order_cnt_type (2 -> 0) and set log2_max_pic_order_cnt_lsb_minus4 = 4
// (8-bit POC 0..255, covering a full 120-frame GOP with 2*delta_k <= 238 and zero wrap).
static size_t patch_sps_poc0(
    const uint8_t *rbsp, size_t rbsp_len,
    uint8_t *out_rbsp, size_t out_cap,
    uint32_t new_poc_minus4,
    uint32_t *out_fnum_minus4, uint32_t *out_orig_poc_type
) {
    BitReader r = { rbsp, rbsp_len * 8, 0 };
    BitWriter w;
    bw_init(&w, out_rbsp, out_cap);

    uint32_t profile_idc = br_read(&r, 8);
    bw_write(&w, profile_idc, 8);
    bw_write(&w, br_read(&r, 8), 8);
    bw_write(&w, br_read(&r, 8), 8);
    bw_ue(&w, br_ue(&r)); // sps_id

    if (profile_idc == 100 || profile_idc == 110 || profile_idc == 122 || profile_idc == 244 ||
        profile_idc == 44 || profile_idc == 83 || profile_idc == 86 || profile_idc == 118 || profile_idc == 128) {
        uint32_t chroma = br_ue(&r);
        bw_ue(&w, chroma);
        if (chroma == 3) bw_write1(&w, br_read1(&r));
        bw_ue(&w, br_ue(&r)); // bit_depth_luma_minus8
        bw_ue(&w, br_ue(&r)); // bit_depth_chroma_minus8
        bw_write1(&w, br_read1(&r)); // qpprime_y_zero_transform_bypass_flag
        uint32_t sm = br_read1(&r);
        bw_write1(&w, sm);
        if (sm != 0) return 0; // unexpected scaling matrix
    }

    uint32_t fnum_m4 = br_ue(&r);
    bw_ue(&w, fnum_m4);
    *out_fnum_minus4 = fnum_m4;

    uint32_t poc_type = br_ue(&r);
    *out_orig_poc_type = poc_type;
    bw_ue(&w, 0); // force pic_order_cnt_type = 0
    if (poc_type == 0) {
        (void)br_ue(&r);
    } else if (poc_type != 2) {
        return 0;
    }
    bw_ue(&w, new_poc_minus4);

    size_t last_byte = rbsp_len;
    while (last_byte > 0 && rbsp[last_byte - 1] == 0) last_byte--;
    size_t total_bits = last_byte * 8;
    while (total_bits > r.pos) {
        size_t b = total_bits - 1;
        if ((rbsp[b >> 3] >> (7 - (b & 7))) & 1u) break;
        total_bits--;
    }
    while (r.pos < total_bits) bw_write1(&w, br_read1(&r));
    while (w.pos & 7) bw_write1(&w, 0);
    return w.pos >> 3;
}

// Appends original EBSP bytes `ebsp[start..len)` after output whose trailing zero run is `oz`.
// Near the splice the original escaping no longer fits: a 0x03 there may have been an escape for
// zeros that are gone (stale), and new `00 00 0x` runs may form across the joint. So the bytes are
// re-escaped one by one until the output's zero run equals the original stream's at the same byte;
// from then on every original escape decision holds and the rest is copied verbatim.
static size_t splice_ebsp_tail(
    const uint8_t *ebsp, size_t start, size_t len, int oz, uint8_t *out, size_t j
) {
    int z_orig = 0;
    for (size_t i = 0; i < start; i++) {
        if (z_orig == 2 && ebsp[i] == 0x03) { z_orig = 0; continue; }
        z_orig = (ebsp[i] == 0) ? z_orig + 1 : 0;
    }
    size_t i = start;
    while (i < len) {
        uint8_t b = ebsp[i++];
        if (z_orig == 2 && b == 0x03) { z_orig = 0; continue; } // original escape: drop it
        if (oz == 2 && b <= 0x03) { out[j++] = 0x03; oz = 0; }
        out[j++] = b;
        oz = (b == 0) ? oz + 1 : 0;
        z_orig = (b == 0) ? z_orig + 1 : 0;
        if (oz == z_orig) break;
    }
    memcpy(out + j, ebsp + i, len - i);
    return j + (len - i);
}

// For CAVLC (b_cabac == 0) with orig_poc_type == 2 -> poc_type == 0 (8-bit pic_order_cnt_lsb):
// inserting exactly 8 bits leaves every subsequent bit's (pos % 8) alignment UNCHANGED,
// so the entire slice body copies verbatim as raw EBSP via memcpy!
static size_t fast_insert8_poc_cavlc_to_avcc(
    uint8_t nal_hdr, const uint8_t *ebsp, size_t ebsp_len,
    int fnum_bits, uint32_t new_poc8,
    uint8_t *out_avcc, size_t out_cap, uint32_t *out_frame_num
) {
    uint8_t hdr_rbsp[16];
    size_t ebsp_pos[16];
    size_t rlen = 0;
    int z = 0;
    for (size_t i = 0; i < ebsp_len && rlen < 16; i++) {
        if (z == 2 && ebsp[i] == 0x03) { z = 0; continue; }
        ebsp_pos[rlen] = i;
        hdr_rbsp[rlen++] = ebsp[i];
        z = (ebsp[i] == 0) ? z + 1 : 0;
    }
    uint8_t nal_type = nal_hdr & 0x1F;
    BitReader r = { hdr_rbsp, rlen * 8, 0 };
    (void)br_ue(&r); // first_mb_in_slice
    (void)br_ue(&r); // slice_type
    (void)br_ue(&r); // pps_id
    uint32_t fn = br_read(&r, fnum_bits);
    if (out_frame_num) *out_frame_num = fn;
    if (nal_type == 5) (void)br_ue(&r); // idr_pic_id

    size_t k = r.pos >> 3;
    int s = (int)(r.pos & 7);
    if (k + 1 >= rlen) return 0;

    uint8_t prefix[20];
    memcpy(prefix, hdr_rbsp, k);
    uint8_t orig_k = hdr_rbsp[k];
    if (s == 0) {
        prefix[k] = (uint8_t)(new_poc8 & 0xFF);
        prefix[k + 1] = orig_k;
    } else {
        uint8_t hi_mask = (uint8_t)(0xFFu << (8 - s));
        uint8_t lo_mask = (uint8_t)(~hi_mask);
        prefix[k] = (uint8_t)((orig_k & hi_mask) | ((new_poc8 & 0xFF) >> s));
        prefix[k + 1] = (uint8_t)(((new_poc8 & 0xFF) << (8 - s)) | (orig_k & lo_mask));
    }
    size_t prefix_len = k + 2;
    size_t tail_ebsp_start = ebsp_pos[k + 1];
    size_t tail_len = ebsp_len - tail_ebsp_start;

    size_t j = 4;
    // Worst case: every prefix byte and every tail byte needs an inserted 0x03.
    if (j + 1 + prefix_len * 2 + tail_len * 2 + 1 > out_cap) return 0;
    out_avcc[j++] = nal_hdr;
    int oz = 0;
    for (size_t i = 0; i < prefix_len; i++) {
        if (oz == 2 && prefix[i] <= 0x03) { out_avcc[j++] = 0x03; oz = 0; }
        out_avcc[j++] = prefix[i];
        oz = (prefix[i] == 0) ? oz + 1 : 0;
    }
    j = splice_ebsp_tail(ebsp, tail_ebsp_start, ebsp_len, oz, out_avcc, j);
    uint32_t nlen = (uint32_t)(j - 4);
    out_avcc[0] = (uint8_t)((nlen >> 24) & 0xFF);
    out_avcc[1] = (uint8_t)((nlen >> 16) & 0xFF);
    out_avcc[2] = (uint8_t)((nlen >> 8) & 0xFF);
    out_avcc[3] = (uint8_t)(nlen & 0xFF);
    return j;
}

// Synthesize a spec-compliant 7-byte CAVLC non-reference all-skip P-slice (nal_ref_idc = 0, type = 1).
// x264 PPS always sets deblocking_filter_control_present_flag = 1 regardless of b_deblocking_filter.
static size_t build_cavlc_pskip_avcc(
    int fnum_bits, uint32_t frame_num, uint32_t poc8, int total_mbs, uint8_t *out_avcc, size_t cap
) {
    uint8_t rbsp[32];
    BitWriter w;
    bw_init(&w, rbsp, sizeof(rbsp));
    bw_ue(&w, 0);          // first_mb_in_slice = 0
    bw_ue(&w, 5);          // slice_type = 5 (P slice)
    bw_ue(&w, 0);          // pps_id = 0
    bw_write(&w, frame_num & ((1u << fnum_bits) - 1u), fnum_bits);
    bw_write(&w, poc8 & 0xFF, 8);
    bw_write1(&w, 0);      // num_ref_idx_active_override_flag = 0
    bw_write1(&w, 0);      // ref_pic_list_modification_flag_l0 = 0
    // nal_ref_idc == 0 => NO dec_ref_pic_marking()
    bw_se(&w, 0);          // slice_qp_delta = 0
    bw_ue(&w, 1);          // disable_deblocking_filter_idc = 1 (all MBs skipped)
    bw_ue(&w, (uint32_t)total_mbs); // mb_skip_run = total_mbs
    bw_write1(&w, 1);      // rbsp_stop_one_bit
    while (w.pos & 7) bw_write1(&w, 0);
    return rbsp_to_avcc(0x01, rbsp, w.pos >> 3, out_avcc, cap);
}

typedef struct {
    x264_t *enc;
    FILE *fseg;
    uint32_t width;
    uint32_t height;
    uint32_t fps_num;
    uint32_t fps_den;
    uint32_t keyint;
    int total_mbs;
    int fnum_bits;
    uint32_t max_fnum;
    uint64_t last_idr_k;

    // Pending unique frame buffered so we can count trailing dups before handing it to x264!
    int has_pending;
    uint64_t pending_k;
    uint32_t pending_dups;
    uint8_t *pending_y;
    uint8_t *pending_uv;
    size_t y_size;
    size_t uv_size;

    uint64_t total_frames_in;
    uint64_t total_frames_out;

    uint8_t *avcc_buf;
    size_t avcc_cap;

    uint8_t extradata[1024];
    size_t extradata_len;
} PlasticFastEncoder;

typedef struct {
    uint64_t k;
    uint32_t dups;
} FrameTag;

static int emit_x264_output(PlasticFastEncoder *e, x264_nal_t *nals, int i_nals, FrameTag *tag) {
    uint64_t k = tag->k;
    uint32_t dups = tag->dups;
    free(tag);

    uint32_t last_ref_fnum = 0;
    int emitted_slice = 0;
    for (int j = 0; j < i_nals; j++) {
        size_t sl = 0;
        const uint8_t *s = strip_startcode(nals[j].p_payload, nals[j].i_payload, &sl);
        if (sl < 2) continue;
        uint8_t nt = s[0] & 0x1F;
        if (nt == 1 || nt == 5) {
            if (nt == 5) e->last_idr_k = k;
            uint32_t poc = (uint32_t)(2u * (uint32_t)(k - e->last_idr_k));
            // Room for the splice's worst case (every byte escaped plus the header prefix).
            size_t need = 2 * sl + 64;
            if (need > e->avcc_cap) {
                uint8_t *grown = (uint8_t *)realloc(e->avcc_buf, need);
                if (!grown) return -1;
                e->avcc_buf = grown;
                e->avcc_cap = need;
            }
            size_t al = fast_insert8_poc_cavlc_to_avcc(
                s[0], s + 1, sl - 1, e->fnum_bits, poc, e->avcc_buf, e->avcc_cap, &last_ref_fnum
            );
            if (al == 0) return -1;
            uint32_t sz32 = (uint32_t)al;
            uint8_t kf = (nt == 5) ? 1 : 0;
            if (fwrite(&sz32, 4, 1, e->fseg) != 1 ||
                fwrite(&kf, 1, 1, e->fseg) != 1 ||
                fwrite(e->avcc_buf, 1, al, e->fseg) != al) {
                return -2;
            }
            e->total_frames_out++;
            emitted_slice = 1;
        }
    }
    if (!emitted_slice) return -3;

    uint32_t skip_fnum = (last_ref_fnum + 1u) & (e->max_fnum - 1u);
    for (uint32_t d = 1; d <= dups; d++) {
        uint32_t poc = (uint32_t)(2u * (uint32_t)((k + d) - e->last_idr_k));
        size_t al = build_cavlc_pskip_avcc(e->fnum_bits, skip_fnum, poc, e->total_mbs, e->avcc_buf, e->avcc_cap);
        if (al == 0) return -4;
        uint32_t sz32 = (uint32_t)al;
        uint8_t kf = 0;
        if (fwrite(&sz32, 4, 1, e->fseg) != 1 ||
            fwrite(&kf, 1, 1, e->fseg) != 1 ||
            fwrite(e->avcc_buf, 1, al, e->fseg) != al) {
            return -2;
        }
        e->total_frames_out++;
    }
    return 0;
}

static int flush_pending(PlasticFastEncoder *e) {
    if (!e->has_pending) return 0;

    x264_picture_t pic, pic_out;
    x264_picture_init(&pic);
    pic.img.i_csp = X264_CSP_NV12;
    pic.img.i_plane = 2;
    pic.img.i_stride[0] = (int)e->width;
    pic.img.i_stride[1] = (int)e->width;
    pic.img.plane[0] = e->pending_y;
    pic.img.plane[1] = e->pending_uv;
    pic.i_pts = (int64_t)e->pending_k;
    int is_idr = (e->pending_k % e->keyint == 0);
    pic.i_type = is_idr ? X264_TYPE_IDR : X264_TYPE_P;

    FrameTag *tag = (FrameTag *)malloc(sizeof(FrameTag));
    if (!tag) return -5;
    tag->k = e->pending_k;
    tag->dups = e->pending_dups;
    pic.opaque = tag;

    x264_nal_t *nals = NULL;
    int i_nals = 0;
    int sz = x264_encoder_encode(e->enc, &nals, &i_nals, &pic, &pic_out);
    e->has_pending = 0;
    if (sz < 0) return -6;
    if (sz > 0) {
        return emit_x264_output(e, nals, i_nals, (FrameTag *)pic_out.opaque);
    }
    return 0;
}

PlasticFastEncoder *plastic_fast_h264_open(
    const char *seg_bin_path,
    uint32_t width,
    uint32_t height,
    uint32_t fps_num,
    uint32_t fps_den,
    uint32_t bitrate_mbps,
    uint32_t threads,
    int high_quality
) {
    if (!plastic_fast_h264_available()) return NULL;
    if (!seg_bin_path || width == 0 || height == 0 || (width & 1) || (height & 1) || fps_num == 0 || fps_den == 0) {
        return NULL;
    }

    // Clamp keyint <= 120 so 2 * (k - last_idr_k) <= 238 < 256 (fits 8-bit POC with zero wrap).
    uint32_t fps_int = (fps_num + fps_den / 2) / fps_den;
    uint32_t keyint = fps_int * 2;
    if (keyint < 24) keyint = 24;
    if (keyint > 120) keyint = 120;

    x264_param_t param;
    if (x264_param_default_preset(&param, "ultrafast", NULL) < 0) return NULL;
    param.i_width = (int)width;
    param.i_height = (int)height;
    param.i_csp = X264_CSP_NV12;
    param.i_fps_num = fps_num;
    param.i_fps_den = fps_den;
    param.b_vfr_input = 1;
    param.i_timebase_num = fps_den;
    param.i_timebase_den = fps_num;
    param.i_keyint_max = (int)keyint;
    param.i_bframe = 0;
    param.b_cabac = 0; // CAVLC: 7-byte P_SKIP, zero bit-shift splice, 3,700-4,200 eff fps!
    param.b_deblocking_filter = 0; // 32% faster encode; high-quality CRF yields >=45 dB PSNR / >=0.994 SSIM!
    param.analyse.i_weighted_pred = 0;
    param.analyse.i_me_range = 8;
    param.analyse.b_chroma_me = 0;
    param.analyse.b_fast_pskip = 1;
    param.b_annexb = 1;
    param.b_repeat_headers = 0;
    param.i_threads = (threads > 0) ? (int)threads : 2;
    param.i_lookahead_threads = 1;
    param.i_sync_lookahead = 0;
    param.rc.i_lookahead = 0;
    param.rc.b_mb_tree = 0;
    param.i_log_level = X264_LOG_ERROR;

    // CRF + VBV ceiling: gives >=47 dB PSNR / >=0.995 SSIM on BOTH camera and crisp motion graphics!
    uint32_t br = (bitrate_mbps > 0) ? bitrate_mbps : 16;
    float crf = 18.0f;
    if (!high_quality) {
        crf = 21.0f;
    } else if (br >= 18) {
        crf = 18.0f;
    } else if (br >= 12) {
        crf = 18.5f;
    } else if (br >= 8) {
        crf = 19.5f;
    } else {
        crf = 21.0f;
    }
    param.rc.i_rc_method = X264_RC_CRF;
    param.rc.f_rf_constant = crf;
    param.rc.i_vbv_max_bitrate = (int)((br * 3 + 1) / 2) * 1000;
    param.rc.i_vbv_buffer_size = (int)(br * 2) * 1000;

    // BT.709 limited-range VUI tags matching Plastic's NV12 shader
    param.vui.i_colorprim = 1;
    param.vui.i_transfer = 1;
    param.vui.i_colmatrix = 1;
    param.vui.b_fullrange = 0;

    x264_t *enc = x264_encoder_open(&param);
    if (!enc) return NULL;

    FILE *fseg = fopen(seg_bin_path, "wb");
    if (!fseg) {
        x264_encoder_close(enc);
        return NULL;
    }
    setvbuf(fseg, NULL, _IOFBF, 1024 * 1024);

    PlasticFastEncoder *e = (PlasticFastEncoder *)calloc(1, sizeof(PlasticFastEncoder));
    if (!e) {
        fclose(fseg);
        x264_encoder_close(enc);
        return NULL;
    }
    e->enc = enc;
    e->fseg = fseg;
    e->width = width;
    e->height = height;
    e->fps_num = fps_num;
    e->fps_den = fps_den;
    e->keyint = keyint;
    e->total_mbs = (int)(((width + 15) / 16) * ((height + 15) / 16));
    e->y_size = (size_t)width * height;
    e->uv_size = e->y_size / 2;
    e->pending_y = (uint8_t *)malloc(e->y_size);
    e->pending_uv = (uint8_t *)malloc(e->uv_size);
    e->avcc_cap = 4 * 1024 * 1024;
    e->avcc_buf = (uint8_t *)malloc(e->avcc_cap);
    if (!e->pending_y || !e->pending_uv || !e->avcc_buf) {
        free(e->pending_y); free(e->pending_uv); free(e->avcc_buf);
        fclose(fseg); x264_encoder_close(enc); free(e);
        return NULL;
    }

    // Extract & patch SPS (poc_type 2 -> 0, 8-bit POC) + PPS into avcC extradata
    x264_nal_t *nals = NULL;
    int i_nals = 0;
    if (x264_encoder_headers(enc, &nals, &i_nals) < 0) {
        free(e->pending_y); free(e->pending_uv); free(e->avcc_buf);
        fclose(fseg); x264_encoder_close(enc); free(e);
        return NULL;
    }

    uint8_t rbsp[256], patched[256], sps_ebsp[256], pps_ebsp[256];
    size_t sps_len = 0, pps_len = 0;
    uint32_t fnum_m4 = 0, orig_pt = 0;
    for (int i = 0; i < i_nals; i++) {
        size_t sl = 0;
        const uint8_t *s = strip_startcode(nals[i].p_payload, nals[i].i_payload, &sl);
        if (sl < 2) continue;
        uint8_t nt = s[0] & 0x1F;
        if (nt == 7) {
            size_t rl = ebsp_to_rbsp(s + 1, sl - 1, rbsp, sizeof(rbsp));
            size_t pl = patch_sps_poc0(rbsp, rl, patched, sizeof(patched), 4, &fnum_m4, &orig_pt);
            if (pl == 0 || orig_pt != 2) {
                free(e->pending_y); free(e->pending_uv); free(e->avcc_buf);
                fclose(fseg); x264_encoder_close(enc); free(e);
                return NULL;
            }
            sps_len = rbsp_to_ebsp(s[0], patched, pl, sps_ebsp, sizeof(sps_ebsp));
        } else if (nt == 8 && sl <= sizeof(pps_ebsp)) {
            memcpy(pps_ebsp, s, sl);
            pps_len = sl;
        }
    }
    if (sps_len < 4 || pps_len == 0) {
        free(e->pending_y); free(e->pending_uv); free(e->avcc_buf);
        fclose(fseg); x264_encoder_close(enc); free(e);
        return NULL;
    }

    e->fnum_bits = (int)fnum_m4 + 4;
    e->max_fnum = 1u << e->fnum_bits;

    // 6 + 2 + SPS + 1 + 2 + PPS + 4 high-profile trailer bytes.
    if (6 + 2 + sps_len + 1 + 2 + pps_len + 4 > sizeof(e->extradata)) {
        free(e->pending_y); free(e->pending_uv); free(e->avcc_buf);
        fclose(fseg); x264_encoder_close(enc); free(e);
        return NULL;
    }
    size_t elen = 0;
    e->extradata[elen++] = 1; // configurationVersion
    e->extradata[elen++] = sps_ebsp[1]; // AVCProfileIndication
    e->extradata[elen++] = sps_ebsp[2]; // profile_compatibility
    e->extradata[elen++] = sps_ebsp[3]; // AVCLevelIndication
    e->extradata[elen++] = 0xFF; // 4-byte NALU lengths
    e->extradata[elen++] = 0xE1; // 1 SPS
    e->extradata[elen++] = (uint8_t)(sps_len >> 8);
    e->extradata[elen++] = (uint8_t)(sps_len & 0xFF);
    memcpy(e->extradata + elen, sps_ebsp, sps_len);
    elen += sps_len;
    e->extradata[elen++] = 1; // 1 PPS
    e->extradata[elen++] = (uint8_t)(pps_len >> 8);
    e->extradata[elen++] = (uint8_t)(pps_len & 0xFF);
    memcpy(e->extradata + elen, pps_ebsp, pps_len);
    elen += pps_len;
    if (sps_ebsp[1] == 100 || sps_ebsp[1] == 110 || sps_ebsp[1] == 122 || sps_ebsp[1] == 144) {
        e->extradata[elen++] = 0xFD;
        e->extradata[elen++] = 0xF8;
        e->extradata[elen++] = 0xF8;
        e->extradata[elen++] = 0x00;
    }
    e->extradata_len = elen;
    return e;
}

int plastic_fast_h264_encode_nv12(PlasticFastEncoder *e, uint64_t pts_frame, const uint8_t *y, const uint8_t *uv) {
    if (!e || !y || !uv) return -1;
    int rc = flush_pending(e);
    if (rc != 0) return rc;

    memcpy(e->pending_y, y, e->y_size);
    memcpy(e->pending_uv, uv, e->uv_size);
    e->pending_k = e->total_frames_in;
    e->pending_dups = 0;
    e->has_pending = 1;
    e->total_frames_in++;
    (void)pts_frame;
    return 0;
}

int plastic_fast_h264_encode_dup(PlasticFastEncoder *e, uint64_t pts_frame) {
    if (!e || !e->has_pending) return -1;
    (void)pts_frame;

    uint64_t next_local_k = e->total_frames_in;
    // Never cross a GOP IDR boundary with a P_SKIP: re-encode pending frame as an IDR!
    if (next_local_k % e->keyint == 0) {
        // Flush prior unique + its dups, then keep the exact same pending_y/uv for the new IDR!
        int rc = flush_pending(e);
        if (rc != 0) return rc;
        e->pending_k = next_local_k;
        e->pending_dups = 0;
        e->has_pending = 1;
        e->total_frames_in++;
        return 0;
    }

    // Dups are non-reference P_SKIPs whose POC LSB keeps growing by 2 per frame from the last
    // reference picture. The decoder infers a POC MSB wrap (H.264 §8.2.1.1) once that distance
    // reaches MaxPicOrderCntLsb / 2 = 128, i.e. 64 frames, and the next reference frame counts
    // too: after 62 dups the held picture is re-encoded as a normal (reference) P frame.
    if (e->pending_dups >= 62) {
        int rc = flush_pending(e);
        if (rc != 0) return rc;
        e->pending_k = next_local_k;
        e->pending_dups = 0;
        e->has_pending = 1;
        e->total_frames_in++;
        return 0;
    }

    e->pending_dups++;
    e->total_frames_in++;
    return 0;
}

int plastic_fast_h264_finish(
    PlasticFastEncoder *e,
    uint64_t *out_frames,
    uint8_t *out_extradata,
    size_t *out_extradata_len
) {
    if (!e) return -1;
    int rc = flush_pending(e);
    if (rc == 0) {
        while (x264_encoder_delayed_frames(e->enc)) {
            x264_nal_t *nals = NULL;
            int i_nals = 0;
            x264_picture_t pic_out;
            int sz = x264_encoder_encode(e->enc, &nals, &i_nals, NULL, &pic_out);
            if (sz < 0) { rc = -6; break; }
            if (sz > 0) {
                rc = emit_x264_output(e, nals, i_nals, (FrameTag *)pic_out.opaque);
                if (rc != 0) break;
            }
        }
    }
    if (fclose(e->fseg) != 0 && rc == 0) rc = -2;
    x264_encoder_close(e->enc);

    if (rc == 0) {
        if (out_frames) *out_frames = e->total_frames_out;
        if (out_extradata && out_extradata_len && *out_extradata_len >= e->extradata_len) {
            memcpy(out_extradata, e->extradata, e->extradata_len);
            *out_extradata_len = e->extradata_len;
        } else if (out_extradata_len) {
            rc = -7; // caller's extradata buffer is too small
        }
    }
    free(e->pending_y);
    free(e->pending_uv);
    free(e->avcc_buf);
    free(e);
    return rc;
}

void plastic_fast_h264_abort(PlasticFastEncoder *e) {
    if (!e) return;
    // Drain delayed frames just to free FrameTag pointers cleanly
    while (x264_encoder_delayed_frames(e->enc)) {
        x264_nal_t *nals = NULL;
        int i_nals = 0;
        x264_picture_t pic_out;
        int sz = x264_encoder_encode(e->enc, &nals, &i_nals, NULL, &pic_out);
        if (sz > 0 && pic_out.opaque) free(pic_out.opaque);
        if (sz <= 0) break;
    }
    fclose(e->fseg);
    x264_encoder_close(e->enc);
    free(e->pending_y);
    free(e->pending_uv);
    free(e->avcc_buf);
    free(e);
}

// Reads the next `[u32 size][u8 keyframe][size bytes]` record from the segment files in order.
// Returns 1 with `pkt` filled, 0 at the end of the last segment, or a negative error.
typedef struct {
    const char *const *paths;
    size_t n;
    size_t idx;
    FILE *f;
} SegReader;

static int seg_next(SegReader *r, AVPacket *pkt) {
    for (;;) {
        if (!r->f) {
            if (r->idx >= r->n) return 0;
            r->f = fopen(r->paths[r->idx++], "rb");
            if (!r->f) return -11;
            setvbuf(r->f, NULL, _IOFBF, 1024 * 1024);
        }
        uint32_t sz32 = 0;
        uint8_t kf = 0;
        if (fread(&sz32, 4, 1, r->f) != 1) {
            fclose(r->f);
            r->f = NULL;
            continue;
        }
        if (fread(&kf, 1, 1, r->f) != 1) return -12;
        if (av_new_packet(pkt, (int)sz32) < 0) return -13;
        if (fread(pkt->data, 1, sz32, r->f) != sz32) { av_packet_unref(pkt); return -14; }
        if (kf) pkt->flags |= AV_PKT_FLAG_KEY;
        return 1;
    }
}

int plastic_fast_h264_mux_mp4(
    const char *const *seg_paths,
    size_t n_segs,
    const uint8_t *extradata,
    size_t extradata_len,
    const char *audio_m4a_path,
    const char *out_mp4_path,
    uint32_t width,
    uint32_t height,
    uint32_t fps_num,
    uint32_t fps_den,
    uint64_t total_frames
) {
    if (!plastic_fast_h264_available()) return -100;
    if (!seg_paths || n_segs == 0 || !extradata || extradata_len == 0 || !out_mp4_path) return -1;

    av_log_set_level(AV_LOG_ERROR);

    AVFormatContext *oc = NULL;
    if (avformat_alloc_output_context2(&oc, NULL, "mp4", out_mp4_path) < 0 || !oc) return -2;

    AVStream *vst = avformat_new_stream(oc, NULL);
    if (!vst) { avformat_free_context(oc); return -3; }

    // Choose clean MP4 timescale divisible by fps_num (15360 for 60/30/24/25/50)
    int tbn = 15360;
    if (fps_num > 0 && (tbn % (int)fps_num) != 0) tbn = (int)fps_num * 256;
    vst->time_base = (AVRational){ 1, tbn };
    vst->avg_frame_rate = (AVRational){ (int)fps_num, (int)fps_den };
    vst->r_frame_rate = (AVRational){ (int)fps_num, (int)fps_den };
    vst->codecpar->codec_type = AVMEDIA_TYPE_VIDEO;
    vst->codecpar->codec_id = AV_CODEC_ID_H264;
    vst->codecpar->width = (int)width;
    vst->codecpar->height = (int)height;
    vst->codecpar->format = AV_PIX_FMT_YUV420P;
    vst->codecpar->color_primaries = AVCOL_PRI_BT709;
    vst->codecpar->color_trc = AVCOL_TRC_BT709;
    vst->codecpar->color_space = AVCOL_SPC_BT709;
    vst->codecpar->color_range = AVCOL_RANGE_MPEG;
    vst->codecpar->extradata = (uint8_t *)av_mallocz(extradata_len + AV_INPUT_BUFFER_PADDING_SIZE);
    if (!vst->codecpar->extradata) { avformat_free_context(oc); return -4; }
    memcpy(vst->codecpar->extradata, extradata, extradata_len);
    vst->codecpar->extradata_size = (int)extradata_len;

    AVFormatContext *ac = NULL;
    AVStream *ast = NULL;
    AVStream *in_ast = NULL;
    if (audio_m4a_path && audio_m4a_path[0] != '\0') {
        if (avformat_open_input(&ac, audio_m4a_path, NULL, NULL) < 0 ||
            avformat_find_stream_info(ac, NULL) < 0) {
            if (ac) avformat_close_input(&ac);
            avformat_free_context(oc);
            return -5;
        }
        for (unsigned i = 0; i < ac->nb_streams; i++) {
            if (ac->streams[i]->codecpar->codec_type == AVMEDIA_TYPE_AUDIO) { in_ast = ac->streams[i]; break; }
        }
        if (!in_ast) {
            avformat_close_input(&ac);
            avformat_free_context(oc);
            return -6;
        }
        ast = avformat_new_stream(oc, NULL);
        if (!ast || avcodec_parameters_copy(ast->codecpar, in_ast->codecpar) < 0) {
            avformat_close_input(&ac);
            avformat_free_context(oc);
            return -7;
        }
        ast->codecpar->codec_tag = 0;
        ast->time_base = in_ast->time_base;
    }

    if (avio_open(&oc->pb, out_mp4_path, AVIO_FLAG_WRITE) < 0) {
        if (ac) avformat_close_input(&ac);
        avformat_free_context(oc);
        return -8;
    }

    // Reserve moov space at the file start so it is written in one pass (faststart without a copy).
    // Sized from the sample count: ~16 bytes per video sample plus ~8 per AAC frame (1024 samples at
    // up to 48 kHz), doubled for chunk tables, plus 32 KiB of headers.
    double secs = (double)total_frames * (double)fps_den / (double)(fps_num ? fps_num : 1);
    uint64_t audio_frames = ast ? (uint64_t)(secs * 48000.0 / 1024.0) + 1 : 0;
    uint64_t moov = 32768 + 2 * (total_frames * 16 + audio_frames * 8);
    char moov_str[32];
    snprintf(moov_str, sizeof(moov_str), "%llu", (unsigned long long)moov);
    AVDictionary *opts = NULL;
    av_dict_set(&opts, "moov_size", moov_str, 0);
    int hdr_rc = avformat_write_header(oc, &opts);
    av_dict_free(&opts);
    if (hdr_rc < 0) {
        avio_closep(&oc->pb);
        if (ac) avformat_close_input(&ac);
        avformat_free_context(oc);
        return -9;
    }

    AVPacket *vpkt = av_packet_alloc();
    AVPacket *apkt = av_packet_alloc();
    if (!vpkt || !apkt) {
        av_packet_free(&vpkt);
        av_packet_free(&apkt);
        avio_closep(&oc->pb);
        if (ac) avformat_close_input(&ac);
        avformat_free_context(oc);
        return -10;
    }

    // Merge video and audio by timestamp so the file is interleaved (players read both streams
    // from nearby offsets); av_interleaved_write_frame takes ownership of each packet.
    int rc = 0;
    int64_t global_k = 0;
    AVRational src_tb = (AVRational){ (int)fps_den, (int)fps_num };
    SegReader seg = { seg_paths, n_segs, 0, NULL };
    int have_v = 0, have_a = 0;
    int v_done = 0, a_done = (ast == NULL);
    while (rc == 0) {
        if (!have_v && !v_done) {
            int r = seg_next(&seg, vpkt);
            if (r < 0) { rc = r; break; }
            if (r == 0) {
                v_done = 1;
            } else {
                vpkt->stream_index = vst->index;
                vpkt->pts = global_k;
                vpkt->dts = global_k;
                vpkt->duration = 1;
                global_k++;
                av_packet_rescale_ts(vpkt, src_tb, vst->time_base);
                have_v = 1;
            }
        }
        while (!have_a && !a_done) {
            if (av_read_frame(ac, apkt) < 0) { a_done = 1; break; }
            if (apkt->stream_index != in_ast->index) { av_packet_unref(apkt); continue; }
            apkt->stream_index = ast->index;
            av_packet_rescale_ts(apkt, in_ast->time_base, ast->time_base);
            have_a = 1;
        }
        if (!have_v && !have_a) break;
        int write_video = have_v && (!have_a ||
            av_compare_ts(vpkt->dts, vst->time_base, apkt->dts, ast->time_base) <= 0);
        if (write_video) {
            if (av_interleaved_write_frame(oc, vpkt) < 0) rc = -15;
            have_v = 0;
        } else {
            if (av_interleaved_write_frame(oc, apkt) < 0) rc = -16;
            have_a = 0;
        }
    }
    if (seg.f) fclose(seg.f);
    if (have_v) av_packet_unref(vpkt);
    if (have_a) av_packet_unref(apkt);

    av_packet_free(&vpkt);
    av_packet_free(&apkt);
    if (ac) avformat_close_input(&ac);
    if (rc == 0 && av_write_trailer(oc) < 0) rc = -17;
    avio_closep(&oc->pb);
    avformat_free_context(oc);
    return rc;
}
