---
description: Watch an RTSP camera, a web or UDP stream or a capture device in a panel or behind the HUD.
---

# Video

MCS shows a camera in a **Video** panel beside your map, or behind the HUD.

![The Video panel under the HUD and beside the map, showing a camera's picture](./images/video/panel.webp)

| Source             | What it plays                                                  |
| ------------------ | -------------------------------------------------------------- |
| **RTSP camera**    | H.264, H.265 and MJPEG over `rtsp://`                          |
| **Web stream**     | HLS, MJPEG, WebRTC (WHEP), and MP4 or WebM files               |
| **UDP stream**     | H.264 and H.265 sent to this PC as RTP                         |
| **Capture device** | A webcam, or an HDMI or analog video receiver plugged into USB |

::: warning Don't fly by video alone
The picture can freeze or arrive late. Keep the vehicle in sight, and watch the HUD and map.
:::

## Set up your streams

You set a camera up once. After that you pick it by name wherever you want to see it.

1. Open **SETTINGS › Video streams** and press **Add a stream**.
2. Fill in the [camera](#an-rtsp-camera), [web stream](#a-web-stream), [UDP stream](#a-udp-stream) or [capture device](#a-capture-device).
3. Give it a **Name**, such as `Nose camera`. Without one it is listed by its address.
4. Press **Save**.

![SETTINGS › Video streams, listing two cameras](./images/video/streams.webp)

**Edit** changes a stream everywhere it is shown. **Delete**, in the same form, removes it.

## Watch in a panel

1. Press **▾** at the right end of a window's tab bar.
2. Pick **Video**, under **Flight**.
3. Pick the stream from the list at the top of the panel. If you have none yet, the panel shows the form for
   your first one.

For more cameras, add the panel again: each copy shows its own stream. To put one on another monitor, see
[Put a panel in its own window](/guide/layout#put-a-panel-in-its-own-window).

## Watch behind the HUD

1. Right-click the **HUD** tab.
2. Under **Tab settings › Background**, pick the stream.

![The HUD drawn over a camera's picture](./images/video/hud.webp)

The picture fills the HUD, so its edges can be cut off. To see all of it, press **Crop to fill** at the top left of the
HUD; press it again to fill the HUD. A **Video** panel always shows the whole picture. The HUD's pitch ladder shows the vehicle's attitude; it
isn't lined up with the camera's horizon. If the video is lost, the HUD draws its own horizon again and says
**No video**. To go back, pick **Horizon**.

## An RTSP camera

![The source form: RTSP camera, with its address, transport, user name and password](./images/video/rtsp.webp)

1. Pick **RTSP camera**.
2. Type the **Address** from the camera's manual, such as `rtsp://192.168.144.25:8554/main.264`.
3. Fill in the user name and password if the camera has them.
4. Press **Save** (in a panel, **Watch**).

If the picture falls behind, try the other **Transport**.

## A web stream

1. Pick **Web stream** and type the stream's **Address**.
2. Leave **Kind of stream** on **Find out from the address**. If MCS can't tell, pick the kind.
3. Press **Save** (in a panel, **Watch**).

Use the address of the stream itself, not of the web page that shows it. A WebRTC address usually ends in
`/whep`. Videos on sites such as YouTube don't play here.

## A UDP stream

Some companion computers and digital video links send video straight to your PC instead of waiting to be asked.

1. Pick **UDP stream** and type the **Port** the video is sent to. `5600` is common.
2. Press **Save** (in a panel, **Watch**).
3. Set the sender to send to your PC's address and that port, as RTP with H.264 or H.265.

MCS finds out which of the two it is. With GStreamer on the companion computer, the end of the pipeline looks like this:

```text
… ! h264parse ! rtph264pay config-interval=1 pt=96 ! udpsink host=192.168.1.20 port=5600
```

`192.168.1.20` stands for your PC's address. `config-interval=1` repeats the video's setup, so MCS can start watching at
any time. If Windows asks whether MCS may receive from the network, allow it.

Only one program at a time can listen on a port: close Mission Planner's video, or use another port.

## A capture device

1. Plug the device in and pick **Capture device**.
2. If you see **Allow the camera to list devices**, press it.
3. Pick the **Device** and press **Save** (in a panel, **Watch**).

## While you watch

Point at a panel's picture to see its buttons:

- The list shows another stream, or adds one.
- **Stop** ends the video. **Watch** starts it again.
- **Edit** opens the stream's form.

If the video is lost, MCS keeps trying to get it back. It stops about 10 seconds after you hide the panel, to save
the link, and starts again when you come back.

An RTSP camera, UDP or MJPEG stream shown in several places is received once, so it uses the link once. HLS, WebRTC and
video files are received again for each.

MCS plays no sound and doesn't record.

## If there is no picture

| It says                                             | Try                                                                          |
| --------------------------------------------------- | ---------------------------------------------------------------------------- |
| **The camera didn't answer in time.**               | Check the address, and that this PC is on the camera's network.              |
| **The server refused the user name or password.**   | Press **Edit** and correct them. MCS doesn't try again by itself.            |
| **This computer can't decode H.265 video.**         | Set the camera to H.264.                                                     |
| **This address is a web page, not a video stream.** | Find the address of the stream itself.                                       |
| **Nothing arrives on UDP port …**                   | Check the PC address and port the sender uses, and Windows' firewall.        |
| **Packets arrive, but no … key frame.**             | Set `config-interval=1` on the sender, or a shorter time between key frames. |
| **MCS may not use the camera.**                     | Allow it in Windows' camera privacy settings, then press **Try again now**.  |
| **The device can't be opened**                      | Close other programs that use it.                                            |

## Offline

A camera on your own network plays while MCS is **Offline**, if its address is a local one such as `192.168.…`,
`10.…` or a name ending in `.local`. Streams from the internet don't. **SETTINGS › Online services** has a
**Video streams** setting that turns off RTSP cameras and web streams. UDP streams play in every mode: MCS only listens
for them. See
[Online, offline and map data](/guide/online-offline).

::: tip Your cameras' passwords
Your streams are kept on this PC and are never part of an exported profile. An `rtsp://` or `http://` address isn't
encrypted, so don't reuse a password that matters.
:::
