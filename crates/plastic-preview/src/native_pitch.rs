//! Native macOS time/pitch processing for editor playback.
//!
//! The AudioUnit runs synchronously on the existing feeder thread. Its input
//! callback pulls source-time samples from the mixer; its output is written to
//! the same CPAL ring used by ordinary 1x playback.

use anyhow::{Result, bail};

type PullStereo = Box<dyn FnMut(&mut [f32])>;

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use anyhow::{Context, anyhow};
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    type AudioUnit = *mut c_void;
    type AudioComponent = *mut c_void;
    type OSStatus = i32;
    type UInt32 = u32;

    const AUDIO_UNIT_TYPE_FORMAT_CONVERTER: u32 = u32::from_be_bytes(*b"aufc");
    const AUDIO_UNIT_SUBTYPE_NEW_TIME_PITCH: u32 = u32::from_be_bytes(*b"nutp");
    const AUDIO_UNIT_MANUFACTURER_APPLE: u32 = u32::from_be_bytes(*b"appl");
    const AUDIO_FORMAT_LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
    const AUDIO_FORMAT_FLAG_IS_FLOAT: u32 = 1;
    const AUDIO_FORMAT_FLAG_IS_PACKED: u32 = 8;
    const AUDIO_FORMAT_FLAG_IS_NON_INTERLEAVED: u32 = 32;
    const AUDIO_UNIT_PROPERTY_STREAM_FORMAT: UInt32 = 8;
    const AUDIO_UNIT_PROPERTY_LATENCY: UInt32 = 12;
    const AUDIO_UNIT_PROPERTY_MAXIMUM_FRAMES_PER_SLICE: UInt32 = 14;
    const AUDIO_UNIT_PROPERTY_SET_RENDER_CALLBACK: UInt32 = 23;
    const AUDIO_UNIT_SCOPE_INPUT: UInt32 = 1;
    const AUDIO_UNIT_SCOPE_OUTPUT: UInt32 = 2;
    const AUDIO_UNIT_SCOPE_GLOBAL: UInt32 = 0;
    const NEW_TIME_PITCH_PARAM_RATE: UInt32 = 0;
    const AUDIO_UNIT_RENDER_ACTION_FLAGS: UInt32 = 0;
    const AUDIO_TIME_STAMP_SAMPLE_TIME_VALID: UInt32 = 1;

    #[repr(C)]
    struct AudioComponentDescription {
        component_type: u32,
        component_subtype: u32,
        component_manufacturer: u32,
        component_flags: u32,
        component_flags_mask: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct AudioStreamBasicDescription {
        sample_rate: f64,
        format_id: u32,
        format_flags: u32,
        bytes_per_packet: u32,
        frames_per_packet: u32,
        bytes_per_frame: u32,
        channels_per_frame: u32,
        bits_per_channel: u32,
        reserved: u32,
    }

    #[repr(C)]
    struct AudioBuffer {
        number_channels: u32,
        data_byte_size: u32,
        data: *mut c_void,
    }

    #[repr(C)]
    struct AudioBufferList {
        number_buffers: u32,
        buffers: [AudioBuffer; 2],
    }

    #[repr(C)]
    struct SMPTETime {
        subframes: i16,
        subframe_divisor: i16,
        counter: u32,
        type_: u32,
        flags: u32,
        hours: i16,
        minutes: i16,
        seconds: i16,
        frames: i16,
    }

    #[repr(C)]
    struct AudioTimeStamp {
        sample_time: f64,
        host_time: u64,
        rate_scalar: f64,
        word_clock_time: u64,
        smpte_time: SMPTETime,
        flags: u32,
        reserved: u32,
    }

    #[repr(C)]
    struct AURenderCallbackStruct {
        input_proc: unsafe extern "C" fn(
            *mut c_void,
            *mut u32,
            *mut AudioTimeStamp,
            u32,
            u32,
            *mut AudioBufferList,
        ) -> OSStatus,
        input_proc_ref_con: *mut c_void,
    }

    #[link(name = "AudioToolbox", kind = "framework")]
    unsafe extern "C" {
        fn AudioComponentFindNext(component: AudioComponent, desc: *const AudioComponentDescription) -> AudioComponent;
        fn AudioComponentInstanceNew(component: AudioComponent, out: *mut AudioUnit) -> OSStatus;
        fn AudioComponentInstanceDispose(unit: AudioUnit) -> OSStatus;
        fn AudioUnitSetProperty(unit: AudioUnit, property: UInt32, scope: UInt32, element: UInt32, data: *const c_void, size: UInt32) -> OSStatus;
        fn AudioUnitSetParameter(unit: AudioUnit, parameter: UInt32, scope: UInt32, element: UInt32, value: f32, buffer_offset: UInt32) -> OSStatus;
        fn AudioUnitGetProperty(unit: AudioUnit, property: UInt32, scope: UInt32, element: UInt32, data: *mut c_void, size: *mut UInt32) -> OSStatus;
        fn AudioUnitInitialize(unit: AudioUnit) -> OSStatus;
        fn AudioUnitRender(unit: AudioUnit, flags: *mut UInt32, timestamp: *const AudioTimeStamp, output_bus: UInt32, frames: UInt32, output: *mut AudioBufferList) -> OSStatus;
        fn AudioUnitUninitialize(unit: AudioUnit) -> OSStatus;
    }

    struct Input {
        pull: PullStereo,
        scratch: Vec<f32>,
    }

    unsafe extern "C" fn render_input(
        context: *mut c_void,
        _flags: *mut u32,
        _timestamp: *mut AudioTimeStamp,
        _bus: u32,
        frames: u32,
        data: *mut AudioBufferList,
    ) -> OSStatus {
        if context.is_null() || data.is_null() {
            return -50;
        }
        // SAFETY: AudioUnit invokes this synchronously while TimePitch still
        // owns the boxed Input on the feeder thread.
        let input = unsafe { &mut *context.cast::<Input>() };
        // A two-buffer non-interleaved stereo format was configured below.
        if unsafe { (*data).number_buffers } != 2 {
            return -50;
        }
        // SAFETY: two buffers are present, as checked above.
        let buffers = unsafe { &mut (*data).buffers };
        let samples = frames as usize * 2;
        let plane_bytes = (frames as usize * size_of::<f32>()) as u32;
        if buffers[0].data.is_null()
            || buffers[1].data.is_null()
            || buffers[0].data_byte_size < plane_bytes
            || buffers[1].data_byte_size < plane_bytes
        {
            return -50;
        }
        input.scratch.resize(samples, 0.0);
        (input.pull)(&mut input.scratch);
        // SAFETY: both AU-provided planes hold `frames` f32 samples.
        unsafe {
            let left = buffers[0].data.cast::<f32>();
            let right = buffers[1].data.cast::<f32>();
            for frame in 0..frames as usize {
                *left.add(frame) = input.scratch[frame * 2];
                *right.add(frame) = input.scratch[frame * 2 + 1];
            }
            buffers[0].data_byte_size = plane_bytes;
            buffers[1].data_byte_size = plane_bytes;
        }
        0
    }

    pub struct TimePitch {
        unit: AudioUnit,
        sample_rate: u32,
        sample_time: f64,
        input: *mut Input,
        left: Vec<f32>,
        right: Vec<f32>,
    }

    impl TimePitch {
        pub fn new(sample_rate: u32, rate: f64, pull: PullStereo) -> Result<Self> {
            let desc = AudioComponentDescription {
                component_type: AUDIO_UNIT_TYPE_FORMAT_CONVERTER,
                component_subtype: AUDIO_UNIT_SUBTYPE_NEW_TIME_PITCH,
                component_manufacturer: AUDIO_UNIT_MANUFACTURER_APPLE,
                component_flags: 0,
                component_flags_mask: 0,
            };
            // SAFETY: all AudioUnit calls use the documented Core Audio ABI.
            unsafe {
                let component = AudioComponentFindNext(ptr::null_mut(), &desc);
                if component.is_null() {
                    bail!("Apple NewTimePitch AudioUnit is unavailable");
                }
                let mut unit = ptr::null_mut();
                check(AudioComponentInstanceNew(component, &mut unit), "create NewTimePitch AudioUnit")?;
                let input = Box::into_raw(Box::new(Input { pull, scratch: Vec::new() }));
                let result = Self { unit, sample_rate, sample_time: 0.0, input, left: Vec::new(), right: Vec::new() };
                let format = AudioStreamBasicDescription {
                    sample_rate: sample_rate as f64,
                    format_id: AUDIO_FORMAT_LINEAR_PCM,
                    format_flags: AUDIO_FORMAT_FLAG_IS_FLOAT | AUDIO_FORMAT_FLAG_IS_PACKED | AUDIO_FORMAT_FLAG_IS_NON_INTERLEAVED,
                    bytes_per_packet: 4,
                    frames_per_packet: 1,
                    bytes_per_frame: 4,
                    channels_per_frame: 2,
                    bits_per_channel: 32,
                    reserved: 0,
                };
                check(AudioUnitSetProperty(unit, AUDIO_UNIT_PROPERTY_STREAM_FORMAT, AUDIO_UNIT_SCOPE_INPUT, 0, (&format as *const AudioStreamBasicDescription).cast(), size_of::<AudioStreamBasicDescription>() as u32), "set NewTimePitch input format")?;
                check(AudioUnitSetProperty(unit, AUDIO_UNIT_PROPERTY_STREAM_FORMAT, AUDIO_UNIT_SCOPE_OUTPUT, 0, (&format as *const AudioStreamBasicDescription).cast(), size_of::<AudioStreamBasicDescription>() as u32), "set NewTimePitch output format")?;
                let maximum_frames_per_slice = 8_192u32;
                check(AudioUnitSetProperty(unit, AUDIO_UNIT_PROPERTY_MAXIMUM_FRAMES_PER_SLICE, AUDIO_UNIT_SCOPE_GLOBAL, 0, (&maximum_frames_per_slice as *const u32).cast(), size_of::<u32>() as u32), "set NewTimePitch maximum slice")?;
                let callback = AURenderCallbackStruct {
                    input_proc: render_input,
                    input_proc_ref_con: input.cast(),
                };
                check(AudioUnitSetProperty(unit, AUDIO_UNIT_PROPERTY_SET_RENDER_CALLBACK, AUDIO_UNIT_SCOPE_INPUT, 0, (&callback as *const AURenderCallbackStruct).cast(), size_of::<AURenderCallbackStruct>() as u32), "set NewTimePitch input callback")?;
                check(AudioUnitSetParameter(unit, NEW_TIME_PITCH_PARAM_RATE, AUDIO_UNIT_SCOPE_GLOBAL, 0, rate as f32, 0), "set NewTimePitch rate")?;
                check(AudioUnitInitialize(unit), "initialize NewTimePitch AudioUnit")?;
                Ok(result)
            }
        }

        pub fn render(&mut self, output: &mut [f32]) -> Result<()> {
            if !output.len().is_multiple_of(2) {
                bail!("NewTimePitch output must contain stereo frames");
            }
            let frames = u32::try_from(output.len() / 2).context("NewTimePitch render too large")?;
            let mut buffer = AudioBufferList {
                number_buffers: 2,
                buffers: [
                    AudioBuffer { number_channels: 1, data_byte_size: (frames as usize * size_of::<f32>()) as u32, data: ptr::null_mut() },
                    AudioBuffer { number_channels: 1, data_byte_size: (frames as usize * size_of::<f32>()) as u32, data: ptr::null_mut() },
                ],
            };
            self.left.resize(frames as usize, 0.0);
            self.right.resize(frames as usize, 0.0);
            buffer.buffers[0].data = self.left.as_mut_ptr().cast();
            buffer.buffers[1].data = self.right.as_mut_ptr().cast();
            let timestamp = AudioTimeStamp {
                sample_time: self.sample_time,
                host_time: 0,
                rate_scalar: 0.0,
                word_clock_time: 0,
                smpte_time: SMPTETime { subframes: 0, subframe_divisor: 0, counter: 0, type_: 0, flags: 0, hours: 0, minutes: 0, seconds: 0, frames: 0 },
                flags: AUDIO_TIME_STAMP_SAMPLE_TIME_VALID,
                reserved: 0,
            };
            let mut flags = AUDIO_UNIT_RENDER_ACTION_FLAGS;
            // SAFETY: output and timestamp remain valid for the synchronous render call.
            let status = unsafe { AudioUnitRender(self.unit, &mut flags, &timestamp, 0, frames, &mut buffer) };
            check(status, "render NewTimePitch AudioUnit")?;
            for (frame, pair) in output.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                pair[0] = self.left[frame];
                pair[1] = self.right[frame];
            }
            self.sample_time += frames as f64;
            Ok(())
        }

        pub fn latency_frames(&self) -> u64 {
            let mut seconds = 0.0f64;
            let mut size = size_of::<f64>() as u32;
            // SAFETY: latency is a global Float64 property in seconds.
            let status = unsafe {
                AudioUnitGetProperty(self.unit, AUDIO_UNIT_PROPERTY_LATENCY, AUDIO_UNIT_SCOPE_GLOBAL, 0, (&mut seconds as *mut f64).cast(), &mut size)
            };
            if status == 0 && seconds.is_finite() && seconds > 0.0 {
                (seconds * self.sample_rate as f64).ceil() as u64
            } else {
                0
            }
        }
    }

    impl Drop for TimePitch {
        fn drop(&mut self) {
            // SAFETY: the AudioUnit is disposed before its callback context drops.
            unsafe {
                let _ = AudioUnitUninitialize(self.unit);
                let _ = AudioComponentInstanceDispose(self.unit);
                drop(Box::from_raw(self.input));
            }
        }
    }

    fn check(status: OSStatus, action: &str) -> Result<()> {
        if status == 0 { Ok(()) } else { Err(anyhow!("{action} failed with OSStatus {status}")) }
    }
}

#[cfg(target_os = "macos")]
pub(crate) use platform::TimePitch;

#[cfg(not(target_os = "macos"))]
pub(crate) struct TimePitch;

#[cfg(not(target_os = "macos"))]
impl TimePitch {
    pub fn new(_: u32, _: f64, _: PullStereo) -> Result<Self> {
        bail!("native pitch-preserving playback is only available on macOS")
    }
    pub fn render(&mut self, _: &mut [f32]) -> Result<()> { bail!("native pitch processor unavailable") }
    pub fn latency_frames(&self) -> u64 { 0 }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "native_pitch_tests.rs"]
mod tests;
