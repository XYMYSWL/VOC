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
- 💬 **Chat**: "Channel" is only for people in your voice channel, "Everyone" goes to all people on the server, and direct messages stay between two people; edit (marked "edited"), reply, unsend, reactions, polls, /roll /coin /pick; avatars, online / away / do-not-disturb, name colors and titles (all sent only end-to-end encrypted)
- 🎮 **Gaming**: automatic game mode when a fullscreen game is in front (uses less GPU); shotcaller mode turns everyone else down while the shotcaller talks; signal bars on each person's card and a 10-minute network graph show who's lagging
- 🛡 **Censorship resistant**: traffic looks like random bytes and probes get no response; falls back to TCP when UDP is blocked
- 📶 **Made for weak connections**: low bandwidth mode (works on a phone hotspot) and a network check that tells you where the problem is and how to fix it
- 🔑 **Access codes**: only people with a code can join, and codes can be revoked at any time; invites / QR codes fill everything in; signing in with the same code on a second device asks first
- 🛠 **Channel management**: admins and channel creators can rename, delete and reorder channels (kept across restarts)
- 📱 **Android and iPhone (beta)**: voice, chat and DMs (replies, reactions, photos, polls), sharing your screen (with the phone's own sound) and camera, and watching shares (zoom, landscape full screen), with direct (P2P) connections like on a computer; voice keeps going with the screen off ([details](#phones-beta))
- ⬆ **One-click install and one-click updates**; the server can update itself daily, or run in Docker
- 🌐 **English / 中文 / 日本語 interface**: follows the Windows display language by default; switch any time in Settings → Appearance (or at the top right of the sign-in screen)
- 🎨 **Make it yours**: 8 themes (Mono, Pine, Mist, Cobalt, Terminal, Studio, Plum, Frost), each in light and dark, following Windows by default; people, the shared picture and chat are visible at the same time, the main buttons always sit in one row at the bottom, and both side columns can be resized or collapsed; VOC's own icon set comes in other styles (outline, duotone, solid, tiles) and 6 color schemes; interface size, chat font size and list density are adjustable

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

The Android and iPhone apps have three tabs at the bottom:

- **Channels**: join a voice channel. Inside, share your screen (with the phone's own sound) or camera (you see yourself, and can flip between front and back), or watch someone's share (pinch to zoom, landscape full screen). Tap an avatar to set that person's volume, pick a route or send a DM.
- **Messages**: channel chat, Everyone and DMs, with replies, editing, unsend, reactions, photos, polls and /roll.
- **Me**: the 8 themes, language, input mode, noise suppression, sensitivity, direct (P2P) connections and your safety code.

They are still in **beta** and mostly tested in emulators, so expect rough edges. Playing music, drawing, remote control, sending files and managing channels are desktop-only for now.

- **Android**: download `VOC-Android.apk` from [Releases](https://github.com/XYMYSWL/VOC/releases/latest), open it and allow installing apps from that source. Needs Android 8.0 or later on a 64-bit ARM phone.
- **iPhone**: VOC isn't on the App Store. Download `VOC-iOS-unsigned.ipa` and install it with [AltStore](https://altstore.io) or [Sideloadly](https://sideloadly.io) using your own Apple ID. With a free Apple ID the app has to be re-signed every 7 days. Needs iOS 15 or later.
- Voice keeps going when the screen is off or another app is in front.

### 3. Join a channel

Open VOC, enter a **nickname**, paste the **invite code** your friend sent you and click **Join**. Then click a voice channel on the left to start talking.

- No invite code? Click "No invite code? Enter the address and access code" and fill in the **server address** and **access code**.
- Servers you've joined stay under "My servers"; next time just click **Connect**.
- Sensitivity is automatic by default, so there's nothing to tune; to set it by hand, use **Settings → Audio → Sensitivity**.

## Common tasks

The window has three parts: channels and people online on the left, the room in the middle (everyone's avatars and the shared picture), and chat on the right. The main buttons are in one row at the bottom.

| To do this | Do this |
| --- | --- |
| Mute / deafen | **Mute** and **Deafen** at the bottom, or `Ctrl+M` / `Ctrl+D` (global shortcuts that also work in games and play a tone). Change the keys under Settings → Keys |
| Change volumes | Click someone's avatar: their voice, shared audio and music are separate sliders at the top of their card. Scrolling the mouse wheel over an avatar works too. Everyone at once: the small arrow next to **Deafen**; your own microphone: the small arrow next to **Mute** |
| Share your screen | **Share screen**: pick a screen or window, pick a quality (Gaming / Web and documents / Save data) and click "Start sharing". Resolution, frame rate, encoding, the route for shared audio, "Send over P2P direct only" and more are under "More options" |
| Watch someone's share | Click **Watch** on their picture. Double-click the picture for full screen, Esc to exit. Volume, quality and route, pop out into its own window, and full screen are at the bottom right of the picture |
| Share your camera | **Camera**. To put it on top of your shared screen: Share screen → More options → Add your camera |
| Play music | **Music**, then pick an app that's playing sound |
| Chat | Three tabs on the right: **Channel** (only people in this voice channel), **Everyone** (all people on the server) and **DMs**. The **Chat** button at the bottom shows or hides this column |
| React / reply / edit / unsend | Buttons appear when you point at a message, or right-click it; press ↑ in an empty input box to edit your last message |
| Send an image | The image button at the right of the input box, Ctrl+V to paste a screenshot, or drag it into the window (only sent to people in your channel or that DM, max 20 MB) |
| Polls and dice | The poll button at the right of the input box; type `/roll`, `/coin` or `/pick` |
| DM someone / send a file | Click their avatar → **Direct message** / **Send file**. Closing the DM or VOC wipes it |
| @mention someone | Type `@` in the input box and click a name. They get a Windows notification if VOC isn't in front |
| Avatar, status, name color | Click your own avatar at the bottom left to switch online / away / do not disturb; avatar, title and name color are under Settings → Profile |
| Draw on someone's screen | The pen at the bottom right of the picture: pen, arrow or laser pointer (the sharer must turn on "Let them draw on the picture" under More options) |
| Remote control | The sharer turns on "Allow remote control" when sharing; the viewer asks with the remote control button at the bottom right of the picture; once approved it works, and Ctrl+Alt+Esc takes it back |
| Create / rename / delete / reorder channels | The + next to "Voice channels" creates one; right-click a channel to rename, move or delete it (admins or the channel's creator) |
| Shotcaller | Click the avatar of someone in the channel → **Make shotcaller** |
| Big channels | Switch the room to a list at its top right: one person per row, with volume sliders |
| Theme, light / dark, language | Settings → Appearance; the language can also be changed at the top right of the sign-in screen |
| Save data while watching | Settings button at the bottom right of the picture → Quality → **Smooth** (360p), **Original** to switch back |
| Slow network / limited data | Settings → Network → **Low bandwidth mode** |
| Troubleshoot the network | Settings → Network → **Network check** (UDP reachability, latency and loss, NAT type, NAT probe port, router port mapping, with suggestions). Exported diagnostics include video loss recovery stats and recent logs (teammates appear only as numbers, with an optional number ↔ nickname list) |
| Network graph | Settings → Network (to the server); click someone's avatar → Route → Network graph, last 10 minutes (between you) |
| See how much data you've used | Settings → Network → Advanced → Data this session (since sign-in: voice, screen sharing and images, sent / received) |
| Push to talk | Settings → Audio → Input mode → Push to talk; choose the key under Settings → Keys (a keyboard key or mouse side button; works in games too) |
| Pick a GPU / hardware or software decoding | Settings → Video |
| Hide your IP | Settings → Network → turn off "P2P direct connection". To hide it from one person only: click their avatar → Route → "Never reveal IP" |
| Route to one person | Click their avatar → **Route**: choose the voice route (Auto / Force direct / Via server / relayed by a teammate; applies in both directions) and the video route separately. Changing one doesn't affect anyone else |
| Switch servers / disconnect | Click the server name at the top left |
| Close the window but stay in voice | ✕ minimizes to the system tray; right-click the tray icon to mute, deafen or quit |
| Start with Windows | Settings → About → Start with Windows (signs in and rejoins your last channel) |
| Find the log file | Settings → About → Log file: "Open folder" and "Copy path". Portable version: the `logs` folder next to the program. Installed version: `%LOCALAPPDATA%\Packages\VOC.VoiceChat_v6je519s3qkf6\LocalCache\Local\VOC` |
| Server status | `sudo voc status` on the server: who's online, who's sharing, forwarding bandwidth, NAT probe port |
| Update | Click "Update to …" when it appears at the top of the left column. If GitHub is unreachable, mirrors are used automatically; turn on Settings → About → "Faster updates in mainland China" to always prefer them |

The signal bars at the top right of a person's card show the connection between you and them. You can ignore them most of the time; when it gets bad, the latency or loss is written next to them. Point at them to see which way the voice goes: direct, relayed by a teammate, or via the server.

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
