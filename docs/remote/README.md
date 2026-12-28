# Plastic on your iPhone

Plastic Remote edits the projects on your Mac from your iPhone. The Mac does all the work: it draws the picture, runs the AI chat, transcribes and exports. Your projects stay on the Mac.

You need a Mac with Apple silicon that is on and awake, and an iPhone with iOS 26 or later.

![Editing, colour with scopes, captions and chat on the iPhone](images/iphone.png)

On its side, the iPhone keeps the picture on the left. The timeline or a panel is beside it.

![Adjusting a clip beside the live picture, with the iPhone on its side](images/landscape.png)

## Set it up once

1. On the Mac, open Plastic, then **Settings › iPhone**, and choose **Turn on**. Or run `plastic remote on`.
2. Choose **Pair an iPhone**, or run `plastic remote pair`. A code appears for five minutes.
3. On the iPhone, open Plastic and scan the code.

The phone stays paired. It connects again by itself after either side restarts, sleeps or changes network. The service starts when you log in, and the Plastic window does not have to be open.

If macOS asks whether Plastic may accept incoming connections, choose **Allow**. Until then no iPhone gets through. Settings › iPhone and `plastic remote pair` say so when that is the reason.

## When it does not connect

Tap the name of the Mac at the top of the project list. The iPhone checks what is wrong and says what to do: it is offline, iOS keeps Plastic off the local network, the service on the Mac is off, the two versions do not fit, or nothing answers. In the last case:

1. Wake the Mac. A sleeping Mac cannot answer.
2. Use the same Wi-Fi, or turn on Tailscale on both.
3. On the Mac, look in System Settings › Network › Firewall › Options and allow Plastic.

You can go on editing meanwhile in projects you opened before. Edits wait on the iPhone, also when you close the app, and go to the Mac when it is back. Undo works on them too.

## A video from start to end

1. **Projects › +**: film a clip, or pick clips from Photos or Files in the order you want them. The project takes the shape of the first video.
2. Put the clips in order: hold one and drag it between the others. Trim one with the handles at its ends, or delete it. What follows closes up, and captions and titles stay with their clip. **Close gaps** above the timeline switches that off.
3. **Captions › Transcribe**, then **Cut words**: tap the first and the last word that must go. **Cleanup** finds pauses, filler words and repeats for you.
4. **Media › +** at the playhead: a clip or picture added there goes over the video, without its sound, and under the titles. **Overlay** lifts a clip that is already there.
5. **Titles**: tap one and type.
6. **Audio › Voice, Music & SFX**: use a song from Files, or let the Mac make one. It gets quieter while someone speaks and ends with the video. Cuts leave it in one piece.
7. **Export**. The video goes to Photos.

Days later: hold a clip and choose **Replace clip** to swap it for a new one from Photos. **Search transcript** finds a sentence.

## While you do something else

- Leave the app or lock the iPhone after you start an export, a chat turn or other work on the Mac. iOS shows how far it is, and a notice tells you when it is done or when the chat has a question.
- A finished video goes to Photos by itself, also after you leave the project or restart the app. Switch that off in Export if you do not want it, or turn on **Share when done** to open the share sheet once it finishes while the app is open.
- To start from a video in Photos or Files, share it and choose Plastic.

## Away from home

On the same Wi-Fi there is nothing to set up. For anywhere else, the phone needs a way to reach the Mac:

- **Tailscale** (or another VPN) on both devices. Plastic finds the Mac's Tailscale address by itself.
- **Your own address**, such as a port forward on your router: `plastic remote address my-mac.example.com`. Port 47625 must lead to the Mac.

The Mac stays awake by itself while an iPhone is connected and while something that it started still runs. A Mac that already sleeps cannot answer: `plastic remote stay-awake on` keeps it awake whenever it has power.

## Lost phone

Remove it in **Settings › iPhone**, or with `plastic remote status` and `plastic remote revoke <id>`. Its open connections end within a second, everything that phones started (chat turns, exports, downloads) stops, and it cannot connect again without a new code. `plastic remote off` closes the door for every phone.

## What a paired phone may do

A paired phone can edit, export and chat as you can at the Mac. The chat runs the same local agents with the same abilities, so pair only your own phone.

- Every connection uses TLS 1.3, and both sides prove who they are. The phone's key stays in its Secure Enclave. The phone checks that it talks to the Mac it was paired with.
- A device that is not paired gets no answer except while a pairing code is open, and then only with that code. A code works once and closes after five wrong tries.
- The phone sees the projects in your library, any project that is open in a Plastic window, the media those projects use (also when a file lives elsewhere on the Mac) and their exports. It cannot browse the disk or name a path. When a project misses a file, the Mac looks for one with the same name near its old place, near the project's other media and in the library. When the chat names a picture or a video that lies directly beside the project, where exports go, the phone can open that too.
- To add footage that is already on the Mac, allow it at the Mac in **Settings › iPhone** or with `plastic remote browse on`. The phone can then look through Movies, Downloads, Desktop, Pictures, Music, Documents and mounted drives. It sees folders and media files only, and no hidden folders, apps or photo libraries. The phone cannot turn this on itself.
- Files from the phone and from links are checked before use. Playlists and other formats that point to further files are refused.
- The chat is the exception: its agent can do on the Mac what it can do from the Plastic window. A graphic's code runs in the same sandbox as in the window.

How it works inside is in [protocol.md](protocol.md). Speeds are in [measurements.md](measurements.md).

## Build it yourself

```sh
packaging/macos/release.sh ~/Applications/PlasticTest   # a separate Plastic.app; an installed one is not touched
# With PLASTIC_CODESIGN="<your certificate>" in front, macOS remembers the firewall permission for your next builds.
~/Applications/PlasticTest/Plastic.app/Contents/MacOS/plastic remote on

cd ios && xcodegen generate && open PlasticRemote.xcodeproj
```

To try it on test projects only, set `PLASTIC_LIBRARY` to another library folder and `PLASTIC_REMOTE_DIR` to another state folder, then run `plastic remote serve`.
