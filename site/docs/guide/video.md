---
description: Watch an RTSP camera, a web stream or a capture device beside the map and HUD.
---

# Video

The **Video** panel shows a camera beside your map and HUD.

![The Video panel under the HUD and beside the map, showing a camera's picture](./images/video/panel.webp)

| Source             | What it plays                                                  |
| ------------------ | -------------------------------------------------------------- |
| **RTSP camera**    | H.264, H.265 and MJPEG over `rtsp://`                          |
| **Web stream**     | HLS, MJPEG, WebRTC (WHEP), and MP4 or WebM files               |
| **Capture device** | A webcam, or an HDMI or analog video receiver plugged into USB |

::: warning Don't fly by video alone
The picture can freeze or arrive late. Keep the vehicle in sight, and watch the HUD and map.
:::

## Open the panel

1. Press **▾** at the right end of a window's tab bar.
2. Pick **Video**, under **Flight**.

For more cameras, add the panel again: each copy has its own source. To put one on another monitor, see
[Put a panel in its own window](/guide/layout#put-a-panel-in-its-own-window).

## Watch an RTSP camera

![The source form: RTSP camera, with its address, transport, user name and password](./images/video/rtsp.webp)

1. Pick **RTSP camera**.
2. Type the **Address** from the camera's manual, such as `rtsp://192.168.144.25:8554/main.264`.
3. Fill in the user name and password if the camera has them.
4. Press **Watch**.

If the picture falls behind, try the other **Transport**.

## Watch a web stream

1. Pick **Web stream** and type the stream's **Address**.
2. Leave **Kind of stream** on **Find out from the address**. If MCS can't tell, pick the kind.
3. Press **Watch**.

Use the address of the stream itself, not of the web page that shows it. A WebRTC address usually ends in
`/whep`. Videos on sites such as YouTube don't play here.

## Watch a capture device

1. Plug the device in and pick **Capture device**.
2. If you see **Allow the camera to list devices**, press it.
3. Pick the **Device** and press **Watch**.

## While you watch

Point at the picture to see its buttons:

- **Stop** ends the video. **Watch** starts it again.
- **Change source** opens the form again.

If the video is lost, MCS keeps trying to get it back. It stops about 10 seconds after you hide the panel, to save
the link, and starts again when you come back.

The panel plays no sound and doesn't record.

## If there is no picture

| It says                                             | Try                                                                         |
| --------------------------------------------------- | --------------------------------------------------------------------------- |
| **The camera didn't answer in time.**               | Check the address, and that this PC is on the camera's network.             |
| **The server refused the user name or password.**   | Press **Change source** and correct them. MCS doesn't try again by itself.  |
| **This computer can't decode H.265 video.**         | Set the camera to H.264.                                                    |
| **This address is a web page, not a video stream.** | Find the address of the stream itself.                                      |
| **MCS may not use the camera.**                     | Allow it in Windows' camera privacy settings, then press **Try again now**. |
| **The device can't be opened**                      | Close other programs that use it.                                           |

## Offline

A camera on your own network plays while MCS is **Offline**, if its address is a local one such as `192.168.…`,
`10.…` or a name ending in `.local`. Streams from the internet don't. **SETTINGS › Online services** has a
**Video streams** setting that turns off RTSP cameras and web streams. See
[Online, offline and map data](/guide/online-offline).

::: tip Your cameras' passwords
They are kept on this PC and are never part of an exported profile. An `rtsp://` or `http://` address isn't
encrypted, so don't reuse a password that matters.
:::
