# Measurements

Taken on an M5 Pro MacBook Pro (18 cores, 24 GB) that other builds kept busy: load average 15 to 30 throughout. Expect better numbers on an idle Mac. "Loopback" means the scripted phone (`crates/plastic-remote/examples/phone.rs bench`) on the same Mac, so network time is close to zero and the figures show the Mac's own share.

Test project: one 20 s 1080p30 H.264 clip, shown at 960 × 540.

| What | Median | 95th percentile | Runs | How |
|---|---|---|---|---|
| TLS connect to first answer | 3.3 ms | 3.9 ms | 20 | loopback |
| Round trip on an open connection | under 0.1 ms | 0.1 ms | 100 | loopback |
| Scrub to the next frame | 6.0 ms | 8.0 ms | 60 | loopback |
| Scrub to a random frame | 20 ms | 53 ms | 40 | loopback |
| Edit saved and answered | 63 ms | 90 ms | 20 | loopback |
| Edit to new picture | 114 ms | 146 ms | 20 | loopback |

These are from the last build, at a load average of 9. An earlier build on a busier Mac (load 15 to 30) needed 191 ms for a random frame.

- Random scrubs are limited by the video decoder restarting at a keyframe. The renderer's own trace (`PLASTIC_SEEK_TRACE=1`) puts nearly all of the time in decoding, as in the Mac window.
- Play sends its first frame after 29 to 69 ms, and 5 s of video in 0.15 to 0.4 s. Every frame arrives in order.
- A still is 37 KB. Playback at the default rate is 2.5 Mbit/s plus 128 kbit/s of sound.
- A 20 s 1080p export with H.264 took 3.7 s. The file that the phone received has the same SHA-256 as the file on the Mac.
- The service used 123 to 133 MB of memory while playing, and 195 MB after the whole benchmark.

## Over a network

`badnet.py` puts a slow or failing network between the scripted phone and the service on the same Mac.

| What | 60 ms round trip, 20 Mbit/s | 200 ms round trip, 3 Mbit/s |
|---|---|---|
| Connect to first answer | 200 ms | 620 ms |
| Round trip on an open connection | 64 ms | 205 ms |
| Scrub to the next frame | 87 ms | 319 ms |
| Scrub to a random frame | 208 ms | 829 ms |
| Edit saved and answered | 145 ms | not measured |
| Edit to new picture | 251 ms | not measured |
| Play, first frame | 109 to 195 ms | 431 to 709 ms |
| Play, 5 s of video arrives in | 0.9 to 1.0 s | 5.0 to 5.3 s |

At 3 Mbit/s the default stream only just keeps up. The app lowers the rate when playback stalls; the scripted phone does not.

## Uploads

| What | Result |
|---|---|
| Speed, loopback, 4 parts at a time | 261 to 351 MB/s |
| Check and add a 339 MB video | 6.9 s |
| 339 MB, phone killed and then service restarted on the way | continued at part 18 of 41, same SHA-256 |
| 113 MB over 60 ms and 50 Mbit/s, with every connection cut each 4 s | arrived in 18.9 s, same SHA-256 |

## In the iPhone app

Written by the app itself (`log show --predicate 'category == "timing"'`), in the iOS 27 simulator with a debug build, on the same busy Mac.

| What | Result |
|---|---|
| Edit sent and answered | 57 to 102 ms. Earlier, while builds ran: 99 to 143 ms with outliers of 1 to 2.4 s |
| Still during a scrub | 3 to 7 ms for frames that the Mac drew ahead, 70 to 400 ms for the first ones |
| Play to moving picture | 58 to 79 ms, 230 to 320 ms for the first one after opening. One play after a long pause took 3.5 s, which did not happen again in 6 tries |
| A project from a video in the photo library | 0.9 s from the new project to the clip on the timeline |
| Transcribe 7 s of speech | 5 s |
| A chat edit ("Make the title say Hello phone and colour it yellow") | saved after 8 s. An earlier one ("Add a marker at the playhead") took 22 s, its undo 0.6 s |
| Memory of the app | 100 MB with a project open, 106 MB while playing, 116 MB after scrubbing |
| A .plasticproj of 0.9 MB sent and opened as a project (scripted phone) | 54 ms after the last byte |

## Both sides open, and a network change

On 2026-12-26, simulator app, the service, and a Plastic window in the background with the same project. The app and the service were on one Mac, so a "network change" here is a change of address or port on that Mac, not real Wi-Fi and mobile data:

| What | Result |
|---|---|
| Edit or undo on the phone until the Mac window has it | 0.49 s after it was saved |
| The address that the phone uses goes away, and only another one works | connected over the other one 3.1 s after the loss, of which the Mac was unreachable for about 3 s |
| An edit made while there was no connection | saved 0.1 s after the other address came up |
| 1080p export of 12.2 s, with the check before it | under 6 s after "Export anyway" |
| That export saved to Photos | 17.3 MB, same SHA-256 as on the Mac |

## Bad days, tried in the app

On 2026-12-26, simulator app, over loopback and `badnet.py`:

| What | Result |
|---|---|
| Service off: until the phone says so and what to do | about 5 s |
| Split and delete without a connection, app closed, service back, app opened, project not opened | both edits saved within 2 s of opening the app |
| 44 MB upload, service killed during the first part and back on another port and address | finished 4 s later, same SHA-256 |
| Play at 1 Mbit/s with a 300 ms round trip | picture after 0.6 s, one pause, then steady at a lower rate |
| Four videos from Photos into a new project | one vertical project, clips in the order they were tapped |
| Export, app left at once | "Saved to Photos" notice, same SHA-256 as on the Mac |
| Voice-over of 7.8 s while the picture plays, app closed before it was used | still there, placed at the frame where recording began |

A whole job, done by hand on 2026-12-26 with five spoken clips of 25 s together:

| Step | Result |
|---|---|
| Five clips from Photos into a new project | vertical project after 4 s |
| Transcribe | 16 captions after 2 s |
| Cut a spoken stretch of 2.9 s, from word to word | that stretch gone from picture, sound and captions, the rest unchanged |
| Add a title | the keyboard opens with the old text selected |
| A song of 45 s from Files under a video of 22.2 s | on the Music track, quieter under speech, ends with the video |
| Cut one word under that song | one piece of music, 0.5 s shorter |
| Transcribe again with music in the project | no words from the music; before the fix there were 6 that nobody said |
| Export | 5 s |

| Hold clip 3 of 7, drag it past the left edge and let go | the lanes scroll along, it lands first with its two captions, nothing overlaps |
| Remove pauses with music in the project | 6 pauses, 6.1 s found. The search used to listen to the music too, which can hide them |
| App opened without the Mac, a clip deleted, app closed, Mac back, app opened | the edit arrives without opening the project |
| A clip replaced by one from Photos | in place within 7 s of the tap |

Filming a clip is not tried: the simulator has no camera.

Not measured: a real iPhone on Wi-Fi or mobile data. On this Mac the firewall still kept phones out, and only its owner can allow Plastic there.

## Pairing, tried in the app

On 2026-12-26, simulator app against the service on this Mac:

| Step | Result |
|---|---|
| Open a pairing link on a paired phone | nothing happens |
| `plastic remote revoke` while a project is open | the connection ends and the phone shows that it was removed |
| Wrong code | "That code is not correct", nothing is paired |
| Right code | paired, and the library shows |
| The same code from a second phone | the Mac refuses the connection |

## Every control, through the real service

`sweep.py` asks the service for the same descriptions as the app does, sends a new value for every control of Adjust, every title, look, effect with its own controls, transition, layout and caption preset, and the timeline and canvas edits, in the form that the app sends. It checks each answer and undoes it. On 2026-12-26, in a project of spoken clips: 1166 of 1184 changed the project. 9 changed nothing because they already had that value. 9 were refused with a reason that fits, such as "Not enough footage for 2×".

## Every method, through the real service

`methods.py` goes through every method that the app uses (it reads their names from the Swift code), checks what each one did, and undoes it. On 2026-12-26 it ran on three projects, because each method needs fitting footage. Of 274 checks, 215 did what they should on at least one of them. 4 did not: three had no fitting footage (no face, no second shot, no matching sound), and find and replace had no match there but works in `sweep.py`. 55 were skipped, each with its reason in the report: some are in `sweep.py`, and the rest need a Mac window, a chat turn, an outside service, a large download or a permission that is off by default.
