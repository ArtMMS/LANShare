# LANShare Roadmap

# V0.1 — Foundation

- [x] Define project structure
- [x] Establish basic Host ↔ Client communication
- [x] Connect devices through LAN
- [x] Detect connection and disconnection
- [x] Keep the connection open after the handshake
- [x] Send Bye when a Host or Client exits cleanly
- [x] Measure ping (Ping/Pong round-trip time)

---

# V0.2 — Multi-User Support

- [x] Support multiple clients
- [x] Manage multiple connections
- [x] Identify connected users
- [x] Handle user connections and disconnections
- [x] Save the user name in a local settings file
- [x] Add optional Host password
- [x] Kick a connected client
- [x] Automatic room discovery on the LAN (UDP broadcast)
- [x] Keep manual connection by IP as a fallback

---

# V0.3 — Screen Streaming

- [x] Capture Host screen
- [x] Encode/compress frames
- [x] Transmit screen frames to Clients
- [x] Display the streamed screen on the Client
- [x] Reduce streaming latency
- [x] Optimize bandwidth usage
- [x] Selectable resolution (720p / 1080p) and FPS (15 / 30)

---

# V0.4 — Graphical User Interface & Screen Selection

- [x] Create a single `.exe`
- [x] Create Host and Client GUIs
- [x] Display application version
- [x] Display connection status
- [x] Display connected users
- [x] Broadcast preview for the host
- [x] Ask for a user name on first launch and save it
- [x] Ask for the password when joining a protected room
- [x] Add Host options: kick clients and set a password
- [x] Add a screen sharing button
- [x] Detect multiple monitors
- [x] Display monitor names and previews
- [x] Select and stream a specific monitor
- [x] Detect available windows
- [x] Display window names, application icons and previews
- [x] Select and stream a specific window
- [x] Follow the shared window when it moves, resizes or changes monitor
- [x] Add screen sharing controls and start/stop buttons
- [x] Add resolution and FPS selectors (720p / 1080p, 15 / 30 FPS)
- [x] Add fullscreen mode (F11)

---

# V0.5 — Automatic Updates

- [x] Check for new versions on GitHub
- [x] Compare installed version with the latest version
- [x] Detect available updates automatically
- [x] Notify the user when an update is available
- [x] Add an update/install notification
- [x] Download the new version
- [x] Install the update
- [x] Restart the application after updating

---

# V1.1.0 — Audio Streaming

 [x] Capture system audio
 [x] Select the audio output device (default: Windows default device)
 [x] Transmit audio to connected users
 [x] Synchronize audio with the streamed image
 [x] Individual transmission volume control for each user

 ---

 # V1.2.0 — Soundboard

- [x] Add sound effects (.mp3 / .wav / .ogg, up to 5 seconds) saved in %APPDATA%\LANShare\sfx
- [x] Soundboard button and panel (3 sounds per row)
- [x] Rename, remove and preview sounds locally
- [x] Individual sound effects volume control for each user
- [ ] Play sound effects for everyone in the room (Host and Clients)
- [ ] Anti-spam cooldown enforced by the Host

---

 # V1.2.1 — Soundboard fixes

- [x] One sound at a time: the cooldown lasts as long as the sound that was just played
- [x] Sound effects can be up to 10 seconds long

---

# V1.3.0 — Smart Audio Capture

- [x] Add audio toggle button (🔊) to the monitor/window picker (green = on, red + slash = off, tooltip after 1 s)
- [x] Window mode: capture audio only from the shared app (process tree)
- [x] Handle UWP/Store apps in window mode
- [x] List active audio sessions (apps playing sound)
- [x] Capture each allowed app separately (process loopback INCLUDE)
- [x] Mix all app captures into a single audio stream
- [x] Detect apps that start/stop playing sound during the stream
- [x] Monitor mode: capture the whole system except blocked apps
- [x] Add "Apps excluded from audio" list in Settings (call apps blocked by default)
- [x] Allow adding/removing apps from the excluded list
- [x] Update audio mode when using "Change stream" (monitor ↔ window)

---

# V2.0.0 — Multi-Streaming & Webcam

- [x] Split capture/encode and decode/playback into shared crates (lanshare-stream / lanshare-viewer)
- [x] Protocol v12: stream announcements and watch tickets
- [x] Every user can share their screen (Host and Clients)
- [x] Streams go directly from the streamer to the viewers (no relay through the Host)
- [x] Viewers only receive the streams they chose to watch
- [x] Host coordinates streams: announce, watch tickets, revoke on kick/leave
- [x] Host can watch other users' streams (video, audio, volume, fullscreen)
- [x] Stream controls for Clients (resolution, FPS, monitor/window picker, audio toggle)
- [x] Screen-sharing indicator next to the user's name in the user list
- [x] Select a stream by clicking the user (the user you're watching has a green border)
- [x] "X started streaming" notification for any user

- [x] (FIX) Stream speeds up on a bad connection: steady playback on the viewer
    - Show each frame at its capture time plus a small fixed delay (~100 ms)
    - Use a local clock when the stream has no audio
    - When frames arrive late in a burst, skip to the newest one instead of fast-forwarding
- [x] (FIX) Stream freezes on a bad connection: adaptive bitrate on the streamer
    - Measure every viewer's queue each second on the StreamServer
    - Lower the encoder bitrate when queues grow (with a minimum), raise it back slowly when stable
    - Follow the slowest viewer (one encoder for everyone)
    - Show "Unstable connection" in the info bar
- [x] (FIX) Monitor turns off while watching: Windows power request (like browsers do)
    - Keep the display on and the PC awake while watching a stream
    - Keep the display on and the PC awake while streaming
    - Release the request when watching/streaming stops or when leaving the room
- [x] Watch other streams while streaming

## Room view (default screen)

- [x] Room screen with every user in a grid (like Discord / Google Meet)
    - Grid adapts to the number of users (1, 2, 3–4, 5–6, 7–9...)
    - Each tile shows the camera (when on) or the avatar, the name and a screen-sharing badge
    - The tile of whoever is playing a sound effect lights up (like the user list)
- [x] It is the default screen of the room (Host and Client)
    - Watching a stream replaces it; closing the stream goes back to it
    - Clicking "USERS IN THE ROOM" opens it
    - Clicking someone's avatar in the user list opens it (streaming or not)
- [x] Bottom bar of the room screen
    - Soundboard button
    - Camera button: white = off, green = on
    - Share screen button (monitor icon): white = off, green = on; opens the source picker
- [x] Move the resolution/FPS selectors into the source picker (next to the audio button)

## Camera

- [x] Capture the webcam (Media Foundation)
- [x] Protocol: each stream has a kind (screen or camera); a user can have both at the same time
- [x] Camera goes to everyone in the room automatically, in two qualities
    - 720p for the tiles (room view and camera overlay)
    - Full quality (up to 4K / 60 FPS) only for whoever clicks to watch that camera in big
- [x] Camera icon next to the user's name in the user list (next to the screen icon)
- [x] Settings → Camera
    - Device selector, with a live preview
    - Resolution (up to 4K) and FPS (up to 60), listing only what the device supports

## Camera overlay (while watching a stream)

- [x] Floating 720p widgets with the cameras that are on, over the stream (no avatars), even in fullscreen (F11)
- [x] Each widget can be moved anywhere on the screen and resized
- [x] Right click on a widget shows an option to hide that camera
   - [x] Click on the camera icon on the user feed also hides that camera. Click again shows it up again (make the icon goes red with a risk in the middle)
- [x] Shortcut (default C, configurable in Settings → Shortcuts)
    - Press once: hides all cameras
    - Press again: shows all cameras back, including the ones hidden one by one
- [x] Remember the position and size of each camera between streams

---

## v2.1.0 — Network Overhaul

QUIC Transport
- [x] Replace the TCP connection with QUIC (`quinn`)
- [x] Encrypt all traffic with TLS 1.3 (self-signed certificate generated by the Host)
- [x] Keep room control messages (join, leave, kick, password, user list) on a reliable stream
- [x] Keep soundboard and other events reliable
- [x] Send video frames over an unreliable path (droppable per-frame streams or datagrams)
- [x] Send audio over an unreliable path with a small jitter buffer
- [x] Bump the protocol version and show "update required" to outdated clients

Loss Recovery
- [x] Drop late or incomplete video frames instead of waiting for retransmission
- [x] Freeze on the last good frame instead of showing a corrupted image
- [x] Viewer requests a new keyframe after a lost frame
- [x] Streamer generates a keyframe on request (with a rate limit)
- [x] Periodic keyframe as a fallback

Ping-Based Adaptive Bitrate
- [x] Measure ping (RTT) per viewer in real time
- [x] Detect when ping starts rising above the normal value for that connection
- [x] Lower the bitrate in steps before the stream freezes
- [x] Raise the bitrate slowly when the connection recovers
- [x] With multiple viewers, adapt to the viewer with the worst connection
- [x] Lower the FPS (30 → 15) when the bitrate alone is not enough

Direct Connection (IPv6)
- [x] Listen on IPv4 and IPv6 at the same time (dual-stack)
- [x] Detect the Host's stable public IPv6 address (ignore temporary addresses)
- [x] Show and copy the Host's IPv6 address in the room
- [x] Accept IPv6 addresses in manual connection (`[address]:port`)
- [ ] Room discovery on the LAN over IPv6 (multicast)
- [x] Configurable connection port in Settings
- [x] Add the Windows Firewall rule for LANShare
- [ ] Clear message when the Host cannot be reached (router blocking the port)
- [x] Keep LAN / VPN (Radmin, Hamachi) working as before

Internet Safety
- [x] Limit wrong password attempts on the room per IP [3 attempts - and show in the UI how many attempts are left]
   - If the limit is reached, there will be needed to create another room
- [x] Warning when opening a room reachable from the internet
- [x] Keep the kick limit (blocked after 3 kicks) working with IPv6 addresses
- [x] Make possible to make the host make another use the host insted of him.
   - [x] If he close abrupaptly the room, it will choose the user above to be the new host automatically

- [ ] Invite Links [ 2/5 ]
   - [x] Register the `lanshare://` protocol on Windows (current user, no admin needed)
   - [x] Single instance: if LANShare is already open, send the link to the running app
   - [x] "Copy invite link" button in UI for everyone in the room
   - [ ] Web redirect page (lanshareapp.com/join) that opens the app or offers the download [ https://lanshareapp.com/ ]
   - [x] Ask for the password when the room is protected (never put the password in the link)

- [ ] Room Chat [ 2/5 ]
   - [ ] Send and receive text messages (name, avatar and time)
   - [ ] Clickable links (open in the default browser)
   - [ ] Emoji picker
   - [ ] Unread message indicator and optional notification sound
   - [ ] Chat history only for the current session (not saved to disk)
   - [ ] Admin commands (Host only)
      - [ ] /ban <user> — kick and block the user's IP for this room
      - [ ] /unban <user> — remove the block
      - [ ] /list — show connected users and banned users

- [ ] Show all Screen and Webcam Transmissions of all users on the main room screen
   - [ ] Watch more than a transmission at a time
   - [ ] Don't watch the transmission automatically. Do like Discord and pressa  button to join the transmission as well

---

# V3.0.0 — Browser Viewer

- [ ] General Improvements [ 2/5 ]
   - [ ] Additional Hotkeys (only when app is selected):
      - [ ] Turn Webcam On/Off ( CTRL + W )
      - [ ] Start/Stop Screen Share ( CTRL + S )
   - [ ] Webcam Options like OBS Studio (Settings & Right Click On Own Camera)
        ## Settings
      - [ ] Live preview while adjusting
      - [ ] Brightness, contrast, saturation, hue, gamma, sharpness
      - [ ] White balance, exposure and focus (auto / manual, when the camera supports it)
      - [ ] Settings saved per camera device
        ## Right Click on Own Camera
      - [ ] Rotate (90° / 180° / 270°)
      - [ ] Mirror Camera (Invert, horizontal / vertical flip)
      - [ ] Zoom

- [ ] Browser Viewer [ 4/5 ]
   - [ ] Server
      - [ ] Built-in HTTPS server with a self-signed certificate generated for the current IP (rcgen)
      - [ ] Anyone on the network opens https://ip:port and joins without installing anything ("not secure" warning is expected)
      - [ ] Signaling over secure WebSocket (wss://), same host and port as the page
      - [ ] Toggle in Settings to enable/disable the Browser Viewer (Host)
   - [ ] Watching
      - [ ] WebRTC streaming (H.264 + Opus, no re-encoding; no STUN/TURN needed on LAN)
      - [ ] Room grid with streams, avatars and webcams
      - [ ] Volume control per stream
      - [ ] Fullscreen on a stream
      - [ ] Keep screen on while watching (Wake Lock API)
   - [ ] Phone Camera & Mic
      - [ ] Phone camera as webcam (getUserMedia), front/back switch
      - [ ] Force H.264 in SDP negotiation (some Android browsers prefer VP8)
      - [ ] Auto-pause camera when the tab goes to background (show "Camera paused" to others)
      - [ ] Auto-resume camera when the user comes back (replaceTrack, no renegotiation)
   - [ ] Room Access
      - [ ] Name and avatar selection before joining
      - [ ] Ask for the password when the room is protected
   - [ ] Compatibility
      - [ ] Works on phones (Android Chrome / iOS Safari)
      - [ ] Works on desktop browsers (Chrome / Edge / Firefox / Safari)
      - [ ] Test wss:// with self-signed certificate on iPhone early
   - Limitations:
      - No automatic room discovery (browsers can't do UDP broadcast) — join via QR code or typing the IP
      - Camera pauses if the tab goes to background or the screen is locked (OS restriction; fixed only in the native app)
      - No phone screen sharing (getDisplayMedia is not available on mobile browsers)

---

## Future Updates

- [ ] General Improvements
   - [ ] Suporte a HEVC/AV1 quando a GPU suportar, com fallback para H.264.
   - [ ] Widget de Transmissão ( uma janela pequena e flutuante, sempre por cima, para ver a stream enquanto usa outra coisa. )
        - Botão direito dá a opção de fechar
        - Um botão na transmissão ativa isso

- [ ] Chat Attachments [ 3/5 ]
   - [ ] File transfer channel (chunked, separate from video/audio so streams don't lag)
   - [ ] Paste (Ctrl+V) and drag & drop images into the chat, with preview
   - [ ] Send videos (thumbnail + play in the default player) and make them downloadable
   - [ ] Send .zip and .rar archives, showing name and size
   - [ ] Download button with progress bar; save to a folder chosen in Settings
   - [ ] Max file size set by the Host
   - [ ] Never open received files automatically

- [ ] Unlock 60 FPS Screen Transmission [ 4/5 ]
   - [ ] Capture and encode at 60 FPS (add 60 to the FPS selector)
   - [ ] Test temporal layers (SVC) support on the GPU encoder; fallback: extra encoders on demand
   - [ ] Detect when a single client can't keep up (send queue / ping)
   - [ ] Automatically drop only that client to 30 or 15 FPS to avoid lag
   - [ ] Go back up automatically when the connection recovers (with a delay to avoid flickering)
   - [ ] Show the current FPS on the viewer's side when it was reduced
   - [ ] Adjust the display pacing (anti-"speed up" fix) for 60 FPS

- [ ] Instant Replay [ 3/5 ]
   - [ ] Keep the last 30 s of received video/audio packets in memory (viewer side)
   - [ ] Same for the streamer's own stream
   - [ ] Periodic keyframes so the replay can always start cleanly
   - [ ] Save as video file (H.264 + Opus) with a global shortcut (configurable in Settings)
   - [ ] Replay length option (15 / 30 / 60 s) and output folder in Settings
   - [ ] Notification "Replay saved" with button to open the folder
   - [ ] Toggle to enable/disable (uses RAM)

## V3.0 — Android App [ 5/5 ]  |  (Kotlin + Jetpack Compose)
- [ ] Build the Rust core for Android (cargo-ndk)
- [ ] Avalonia Android project sharing the UI code with Windows
- [ ] Room discovery on Wi-Fi (UDP broadcast + MulticastLock) and manual IP
- [ ] Join via invite link and QR code scanner
- [ ] Watch streams (hardware H.264 decoding via MediaCodec)
- [ ] Stream audio playback (Opus) with volume control
- [ ] Room grid with avatars and webcams
- [ ] Use the phone camera as a webcam
   - [ ] Front and back camera switch
   - [ ] Rotate button (landscape / portrait)
   - [ ] Hardware H.264 encoding via MediaCodec
- [ ] Chat support (text, images, downloads)
- [ ] Keep screen on while watching
- [ ] Distribute as .apk on lanshareapp.com (Play Store later)
- [ ] QR code on the Windows app to join from the phone





 Stream multiple monitors at the same time (only one user)
    - Show untill 3 monitors, one on top of the other, and focus by click in one of them (showing the other ones on the bottom)

 Linux Port

