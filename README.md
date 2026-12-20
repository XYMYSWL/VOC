# VOC

**English** · [简体中文](README.zh-CN.md) · [日本語](README.ja.md)

**Self-hosted, end-to-end encrypted voice chat for gaming with friends.** Voice channels like Discord, except the server is yours, and it can't hear what you say.

[**⬇ Download for Windows**](https://github.com/XYMYSWL/VOC/releases/latest) · [Android / iPhone (beta)](#phones-beta) · [Server setup](docs/服务端部署.md) (Chinese) · [Technical details](docs/技术细节.md) (Chinese) · [Development](docs/开发.md) (Chinese)

## Highlights

- 🔒 **End-to-end encryption**: voice, chat, images, screen sharing and music. The server only forwards ciphertext (post-quantum ML-KEM-768 / ML-DSA-65)
- 🔥 **Burn after reading**: chat, direct messages and images live only in memory and are wiped when VOC closes. Nothing is kept on the server or on disk
- ⚡ **Low latency**: adaptive jitter buffer and 10 ms sound card buffers. Peers connect P2P whenever possible: hole punching starts as soon as you sign in, picks the best path (LAN > IPv6 > IPv4), remembers addresses that worked, and uses a "birthday attack" against symmetric NATs with random ports. If that fails, the teammate with the lowest latency relays your voice, and the server is the last resort. Reconnects automatically
- 🗣 **Voice comes first**: if someone doesn't hear you because the direct or relayed path is actually broken, VOC switches to the server for them automatically. Listeners on bad connections get an extra copy from the server
- 📉 **Works on bad networks**: Opus DRED deep redundancy kicks in when voice loss is high, and lossy direct links send voice and video over two paths at once
- 🖥 **Screen sharing**: up to 1080p 60 fps at up to about 25 Mbps, processed entirely on the GPU (no CPU stolen from your game). Reed-Solomon redundancy scales with packet loss (up to 200%, more for small frames), only missing pieces are retransmitted, and long-term reference frames speed up recovery. The cursor is sent separately, viewers can forward to each other, and computer audio can be shared too. Viewers can watch full screen, pick "Smooth" to save data, or choose "Smoothness first / Latency first" playback. Sharers can set "P2P only" so video never touches the server
- 🎵 **Music**: stream one app's audio (a music player, for example) to the channel; everyone sets their own volume. Lost music and voice packets are resent by the server, and the playback buffer adapts to the network and stretches audio without changing pitch when it runs low, so it doesn't stutter
- 📷 **Camera · drawing · remote control**: share your camera, or overlay it in a corner of your screen share (picture in picture); viewers can circle, draw arrows or use a laser pointer on a shared screen (shown only on the sharer's screen, not recorded into the video); with the sharer's approval a viewer can control the mouse and keyboard (Ctrl+Alt+Esc takes it back at any time); people who aren't watching see a thumbnail on the card
- 🎙 **Audio processing**: AI noise suppression (RNNoise), echo cancellation (works with speakers), keyboard / mouse click suppression; auto sensitivity (no threshold to tune) or push to talk; stereo microphone (singing, instruments; noise suppression and echo cancellation optional)
- 💬 **Chat**: edit (marked "edited"), reply, unsend, reactions, polls, /roll /coin /pick; avatars, online / away / do-not-disturb, name colors and titles (all sent only end-to-end encrypted)
- 🎮 **Gaming**: automatic game mode when a fullscreen game is in front (uses less GPU); shotcaller mode turns everyone else down while the shotcaller talks; signal bars and a 10-minute network graph show who's lagging
- 🛡 **Censorship resistant**: traffic looks like random bytes and probes get no response; falls back to TCP when UDP is blocked
- 📶 **Made for weak connections**: low bandwidth mode (works on a phone hotspot) and a network check that tells you where the problem is and how to fix it
- 🔑 **Access codes**: only people with a code can join, and codes can be revoked at any time; invites / QR codes fill everything in; signing in with the same code on a second device asks first
- 🛠 **Channel management**: admins and channel creators can rename, delete and reorder channels (kept across restarts)
- 📱 **Android and iPhone (beta)**: voice, chat and DMs (replies, reactions, photos, polls), screen and camera sharing, and watching shares from your phone, with direct (P2P) connections like on a computer; voice keeps going with the screen off ([details](#phones-beta))
- ⬆ **One-click install and one-click updates**; the server can update itself daily, or run in Docker
- 🌐 **English / 中文 / 日本語 interface**: follows the Windows display language by default; switch any time in Settings → Appearance (or at the top right of the sign-in screen)
- 🎨 **Make it yours**: VOC's own icon set in 4 styles (outline, duotone, solid, tiles) × 6 color schemes (match theme, colorful, neon, sunset, mono, custom); 4 color themes in light and dark; compact density, icons-only buttons; a voice ring around whoever is talking

## Quick start

### 1. Set up the server (admin, once)

On a Linux server with a public IP, run:

```bash
curl -fsSL https://github.com/XYMYSWL/VOC/releases/latest/download/get.sh | sudo bash
```

It prints the first access code when it's done. Common commands afterwards:

```bash
sudo voc gen-code --note Alice --addr your.public.ip.or.domain   # create an access code, plus an invite and QR code
sudo voc list-codes              # list codes and when each was last online
sudo voc admin add <ID>          # let someone else manage channels (the first code from the installer is already an admin)
sudo voc upgrade                 # upgrade to the latest version (codes and config are kept)
sudo voc auto-update on          # update daily (off by default; only same-protocol versions, waits while people are online)
sudo voc video-limit 1.5         # low server bandwidth: forward at most 1.5 Mbps of screen share video (off = no limit)
```

Or with Docker:

```bash
docker run -d --name voc --restart unless-stopped --network host -v voc-data:/data ghcr.io/xymyswl/voc-server
docker exec voc /voc-server gen-code --note Alice --codes /data/voc-codes.json
```

> 0.7 works together with 0.6.x (same protocol): new clients work on old servers, but channel management, shotcaller mode, audio resends and the second-device prompt need the server on 0.7 too. 0.5.x is not compatible.

> On a cloud server, open **TCP and UDP 7878** in the provider's security group, plus **UDP 7879** (NAT probing, optional: it makes NAT type detection accurate and improves direct connection rates). For a Windows server, other ports, offline install and uninstalling, see [Server setup](docs/服务端部署.md) (Chinese). The server's command-line output is currently in Chinese.

### 2. Install the client (everyone)

Download [**`VOC-Setup.exe`**](https://github.com/XYMYSWL/VOC/releases/latest) and double-click it. VOC opens when the install finishes.

- The first time, Windows asks whether to allow changes: click **Yes** (this trusts VOC's signing certificate; you're only asked once).
- If you see "Windows protected your PC", click **More info → Run anyway**.
- Prefer not to install? Download `VOC-portable.zip`, unzip it and run it.

#### Phones (beta)

The Android and iPhone apps can join voice channels, chat in channels and DMs (reply, edit, unsend, reactions, photos, polls, /roll), share the screen or camera (with a preview of yourself), watch someone's share, and choose direct (P2P) connections per person. They are still in beta and mostly tested in emulators, so expect rough edges. Music, drawing, remote control and most settings are desktop-only for now.

- **Android**: download `VOC-Android.apk` from [Releases](https://github.com/XYMYSWL/VOC/releases/latest), open it and allow installing apps from that source. Needs Android 8.0 or later on a 64-bit ARM phone.
- **iPhone**: VOC isn't on the App Store. Download `VOC-iOS-unsigned.ipa` and install it with [AltStore](https://altstore.io) or [Sideloadly](https://sideloadly.io) using your own Apple ID. With a free Apple ID the app has to be re-signed every 7 days. Needs iOS 15 or later.
- Voice keeps going when the screen is off or another app is in front.

### 3. Join a channel

Enter the **server address**, a **nickname** and your **access code** (if you got an invite, just paste it into "Server address" and everything is filled in) → sign in → click a voice channel on the left to start talking.

New installs use "Auto sensitivity", so there's nothing to tune; to set it by hand, switch to "Manual threshold" under **⚙ Settings → Audio**.

## Common tasks

| To do this | Do this |
| --- | --- |
| Mute / deafen | `Ctrl+M` / `Ctrl+D` (global shortcuts that also work in games and play a tone), or the buttons at the bottom left. Change them under Settings → Keys |
| Change one person's volume | Right-click their name |
| Share your screen | **🖥 Share screen** at the bottom left. Pick resolution, frame rate and quality (Standard / High / Ultra), and optionally "Also share computer audio", "Send fewer frames when little changes", "Lower resolution automatically on poor networks", "Lower bitrate early when latency rises" and "Send over P2P direct only" |
| Watch someone's share | Click **📺 Watch** next to their name. Double-click the picture for full screen, Esc to exit. Switch between "Smoothness first / Latency first" at the top |
| Play music | **🎵** at the bottom left, then pick an app that's playing sound |
| Send an image | The image button to the left of the chat box, Ctrl+V to paste a screenshot, or drag it into the window (only people in your channel get it, max 20 MB) |
| Direct message | Right-click a name → **💬 Direct message**. A tab appears above the chat; click its ✕ to close and wipe it |
| @mention someone | Type `@` in the chat box and click a name. They get a Windows notification if VOC isn't in front |
| React to a message | Right-click a message and pick an emoji; pick it again to remove it |
| Save data while watching | Click **Smooth** (360p) at the top of the viewer, **Original** to switch back |
| Slow network / limited data | Settings → Network → **Low bandwidth mode** |
| Troubleshoot the network | Settings → Network → **Network check** (UDP reachability, latency and loss, NAT type, NAT probe port, router port mapping, with suggestions). Exported diagnostics include video loss recovery stats and recent logs (teammates appear only as numbers, with an optional number ↔ nickname list) |
| Find the log file | Settings → About → Diagnostics shows the path, with "Open log folder" and "Copy log path". Portable version: the `logs` folder next to the program. Installed version: `%LOCALAPPDATA%\Packages\VOC.VoiceChat_v6je519s3qkf6\LocalCache\Local\VOC` |
| See how much data you've used | Settings → Network: data sent / received this session (since sign-in) |
| Server status | `sudo voc status` on the server: who's online, who's sharing, forwarding bandwidth, NAT probe port |
| Push to talk | Settings → Keys → Input mode → Push to talk (a keyboard key or mouse side button; works in games too) |
| Pick a GPU / hardware or software decoding | Settings → Video |
| Hide your IP | Settings → Network → turn off "P2P direct connection", or right-click someone and check "Never reveal IP" to hide it from just them |
| Route to one person | Right-click their name: choose the voice route (Auto / Force direct / Via server / relayed by a teammate; applies in both directions) and the video route separately. Changing one doesn't affect anyone else |
| Close the window but stay in voice | ✕ minimizes to the system tray; right-click the tray icon to mute, deafen or quit |
| Start with Windows | Settings → About → Start with Windows (signs in and rejoins your last channel) |
| Change the language | Settings → Appearance → Language, or the selector at the top right of the sign-in screen |
| Edit / poll / dice | Right-click your message → ✏ Edit (or press ↑ in an empty input box); 📊 to the left of the chat box starts a poll; type `/roll`, `/coin` or `/pick` |
| Avatar, status, name color | Settings → Profile; click your own avatar at the bottom left to switch online / away / do not disturb |
| Share your camera | 🖥 Share screen → What to share → Camera |
| Draw on someone's screen | ✏ at the top of the viewer, then pen / arrow / laser pointer (the sharer must allow it in the Share window) |
| Remote control | The sharer turns on "Let viewers request remote control" in the Share window; the viewer clicks 🕹 at the top of the viewer to ask; once approved it works, and Ctrl+Alt+Esc takes it back |
| Rename / delete channels, shotcaller | Right-click a channel (admins or the channel's creator); right-click someone in the channel → Make shotcaller |
| Big channels | Switch the voice room to "List" at the top right |
| Network graph | Settings → Network (to the server); right-click someone → 📈 Network graph (between you) |
| Update | Click **⬆ New** in the top bar when it appears. If GitHub is unreachable, mirrors in mainland China are used automatically; check Settings → About → "Faster updates in mainland China" to always prefer them |

Status under a name: **⇄ 23 ms** direct · **⇄ punching 3s** / **no direct link · via server** / other hole punching states · **↪ via someone 62 ms** relayed by that teammate (hover to compare with the server route) · **🔁 relaying A ↔ B** you're relaying for teammates · **⇄ Voice temporarily via server** they didn't hear you, so voice goes through the server for now · **🎵 app name** playing music. Right-click a name to see how long it takes to hear them.

## Requirements

- Client: Windows 10 1903 or later (64-bit); music and sharing computer audio need Windows 11
- Phones (beta): Android 8.0 or later (64-bit ARM), iOS 15 or later
- Server: 64-bit Linux (x86_64 / arm64 with systemd), or Windows

## Learn more

These documents are currently only in Chinese:

- [Server setup](docs/服务端部署.md): Linux / Windows installation, access code management, ports
- [Technical details](docs/技术细节.md): encryption design, censorship resistance, P2P hole punching, screen share encoding, full feature list
- [Development](docs/开发.md): building, testing, Krisp noise suppression, roadmap

## License

[MIT](LICENSE)
