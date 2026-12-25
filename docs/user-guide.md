# Spyglass Capture: user guide

**Test version.** Keep your current capture program installed. Close it while you test, because two programs cannot use the same key.

## Start

1. Run `Spyglass-Capture-Setup.exe`. It installs for your account only. Windows may warn about an unknown publisher, because this version is not signed.
2. Choose whether Spyglass should start when Windows starts.
3. Start **Spyglass Capture** from the Start menu, in the folder **Nautic Administration Tools**. A spyglass icon appears in the tray, next to the clock. Click it to open the window of Spyglass.

The first time, this window shows your key and a button to try it.

**Without installing:** unzip the portable copy to a folder of your own, for example `Documents\Spyglass`, and start `spyglass.exe`.

To change the start with Windows later, right-click the tray icon and choose **Start with Windows**, or use the first switch in **Settings**. It then waits in the tray, without a window.

If the Print Screen key is taken, Spyglass says so and offers another key.

## Capture

| Key | Captures |
|---|---|
| Print Screen | An area you drag, or a window you click |
| Alt + Print Screen | A window |
| Ctrl + Print Screen | The full screen |
| Shift + Print Screen | The same area as last time |

Press the key, drag, and let go. The picture is copied and saved, so you can paste it at once with Ctrl + V. **Esc** or a right click cancels. The capture also stops when you switch to another program.

The bar at the top of the screen also has All screens, Delay and Copy text. The tray icon offers the same.

A small panel then offers Copy, Edit, Save as, Share and Pin. Pin keeps the picture on top of your other windows. The panel goes away by itself, and your capture stays in the history.

Captures are saved in `Pictures\Spyglass`.

### Change a key

Open **Settings**, go to **Keys** and choose **Change** beside the key. Then press the new key.

Recordings have keys too, but none is set at first: **Record a video** and **Start or stop audio at once**. Turn on **Advanced** for **Record audio**, which opens the window with the sources, and **Stop recording**.

## Record a video

1. Choose **Record a video** in the tray menu or the home window, or press the capture key and then **V**.
2. Drag an area or click a window. **F** records a whole screen.
3. After 3 seconds the recording starts. A small bar shows the time, with **Pause**, **Stop** and **Discard**.

Press the capture key, choose **Stop** or use **Stop recording** in the tray menu to finish. The panel then offers **Play**, **Show in folder** and **Copy**. The video is an MP4 file (H.264 and AAC) in the folder for captures.

- The bar and the red frame are not in the video. The mouse pointer is.
- A window is recorded as the part of the screen where it was. Do not move it, and keep other windows off it.
- One screen at a time. A larger choice keeps the screen with most of it. Very large screens are scaled down to fit 4096 x 2304.
- The sound of the computer is recorded. The microphone is off. Choose other sources under **Settings**, **Advanced**, **Sound in videos**.
- The graphics card makes the video when it can. If videos look wrong or fail, turn off **Use the graphics card for videos** under **Settings**, **Advanced**. The processor then does the work.
- A locked screen or a changed monitor layout stops the recording and saves it. Quitting does the same.

## Record audio

Record as many sources as you like at the same time, for example your microphone and Teams.

**Tell the other people in a conversation, and ask whether they agree.** Teams does not tell them that Spyglass records.

1. Choose **Record audio** in the tray menu or the home window.
2. Tick what to record. The bar beside each source moves when there is sound.
3. Choose **Start recording**. You can close the window.

A small bar shows the time and the level of each source, with **Pause**, **Stop** and **Discard**. Drag it where you like. Captures and videos do not stop the audio, and neither does a locked screen. Quitting stops and saves it.

- For a Teams call, tick **My microphone** and **Teams**. Then other programs are not recorded.
- Do not tick **All sound of this computer** together with a program. You would hear that program twice.
- A program that does not run yet is recorded from the moment it starts.
- When you plug in a headset, **My microphone** and **All sound of this computer** follow it.
- With loudspeakers, your microphone also hears the others. Use a headset for a clean recording.
- **Also keep each source in its own file** puts one file for each source in a folder beside the recording.

The recording is an M4A file in the folder for captures. It is also in the bar of the editor and in the history.

## The editor

Choose **Edit** after a capture, or open the editor without one from the home window.

- At the top: **History**, **Open file** (Ctrl + O), **New capture**, the drawing tools, and **Copy**, **Save as** and **Share**.
- At the right: ready-made quick styles, colour, thickness and other settings of the tool or the chosen shape, and **Effects**. In a narrow window, choose **Properties** to see them.
- At the bottom: **Recent captures**, your whole history with the newest at the left. Scroll with the mouse wheel or the bar. Click a capture to open it. A right click (or Shift + F10) offers **Copy**, **Show file** and **Delete**. A video opens in your video player. **Hide** removes the strip until you close the window.

To work on a picture you already have, choose **Open file**, drop it on the window, or copy it and press Ctrl + V. Spyglass makes its own copy as a new capture, so your file does not change. PNG, JPEG, WebP, BMP and GIF (first frame) work.

Your edits are saved before another capture takes the place of this one.

Choose a tool and draw. Your changes are saved by themselves, and you can still change them later.

**Hide** covers private details with a solid block. Nobody can remove that block from a picture that you copy, save or share. Blur and pixelate are not safe for secrets.

**Your original file in `Pictures\Spyglass` does not change. It still shows what you hid.** So do not send that file. Use Copy, Save as or Share.

An effect makes a new capture. The one you started with stays as it was.

## Find a capture again

Choose **History** in the editor, the home window or the tray. It is a window of its own. Search for a title, a program or a file name, or choose a date. Choose a capture to copy, edit or share it. **Edit** or a double click opens it in the editor. **Add to favourites** makes it easy to find. **Delete** moves the file to the recycle bin. You can also remove it from the history and keep the file.

## Share

For an email or a chat, choose **Copy** and paste the picture there.

**Share** sends it to a destination: a folder, a website or a server. The first time, you choose one. Nothing leaves your computer until you choose Share, and Spyglass asks before it first sends something to a server.

To add a ShareX `.sxcu` file or a Spyglass plugin, open **Settings**, then **Plugins**, and choose **Add from file**. Spyglass shows where it sends your pictures before you add it.

## Use the keyboard

Every window works without a mouse. **Tab** goes to the next control, and **Enter** or **Space** uses it. **Ctrl + W** closes a window. **Esc** cancels what you are doing, but never closes a window with your work.

| In the editor | Does |
|---|---|
| V, A, B, T, S, H, X, P, C | Select, Arrow, Box, Text, Step, Highlight, Hide, Pen, Crop |
| Enter | Places the shape in the middle, or changes the chosen text |
| Page Down, Page Up | Chooses the next or previous shape |
| Arrow keys | Move the chosen shape. With Shift: faster. With Ctrl: change its size |
| Delete | Removes the chosen shape |
| Ctrl + Z, Ctrl + Y | Undo, redo |
| Ctrl + C, Ctrl + S | Copy the picture, save it as another file |
| Ctrl + V | Pastes the copied shape, or else a copied picture as a new capture |
| Ctrl + O | Open a picture from a file |

In **Recent captures**, **Tab** reaches the strip. Left, Right, Home and End choose a capture and **Enter** opens it.

In the history, use the arrow keys to choose a capture. **Enter** edits it and **Delete** asks what to do with the capture.

## Report a problem

Right-click the tray icon and choose **Open log folder**. Send the files with your report. They hold times, error codes and screen sizes. They never hold window titles, file names, text or links.

## Known limits of this test version

- No scrolling capture, presets, GIF or trimming of recordings yet.
- Recording sound of real devices and of Teams was not tried yet. Make a short test before an important call.
- Save as may open slowly.
- It was not tried with several monitors.
- A proxy that asks for a Windows login does not work.

## Remove

**Installed:** choose **Uninstall** in the Windows settings, under **Apps**, **Installed apps**. Your settings and history stay in `%LOCALAPPDATA%\Spyglass Capture`. Delete that folder yourself if you do not need them.

**Portable copy:**

1. Right-click the tray icon. Turn off **Start with Windows** if it is on, then choose **Quit**.
2. Delete the folder of Spyglass. Your settings and history are in it, in `spyglass-data`.

These stay on your computer:

- Your captures, in `Pictures\Spyglass`.
- Passwords and API keys that you entered for a destination, in Windows Credential Manager under `SpyglassCapture`.
- If you let Spyglass take the Print Screen key from Snipping Tool, that key no longer opens Snipping Tool. Turn it on again in the Windows settings, under **Accessibility**, **Keyboard**.
