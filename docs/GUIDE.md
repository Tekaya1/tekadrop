# TekaDrop user guide

[Français](GUIDE.fr.md)

## Connect two computers

1. Install TekaDrop on both and connect both to the same network.
2. If Windows asks about the firewall, allow **private networks**.
3. On both, open **Devices** and press **Pair a device**.
4. On one of them, click the other in the list.
5. Both show six digits. If they are the same, confirm on both. If they differ, say no.

You do this once. Afterwards they connect by themselves.

**The other one is not in the list?** Press **Copy link** on one, send the link to the other in any way, and paste it there. It works once and for two minutes.

## Connect an Android phone

1. Copy the APK to the phone and open it. Android asks whether this source may install apps: allow it.
2. Open TekaDrop on the phone and allow notifications.
3. On the PC: **Devices**, **Pair a device**. A square code appears.
4. On the phone: **Pair a device**, **Scan the code on the PC**. Confirm on the PC.

**Send photos:** select them in the gallery, press **Share**, choose TekaDrop. **Received files** are in Download/TekaDrop.

**Send a folder:** **Transfer**, **Choose a folder**, for example DCIM/Camera. Android does not allow the whole Download folder.

**Clipboard:** text and pictures you copy on the PC arrive by themselves. Android does not let any app read the clipboard in the background, so for the other way open TekaDrop, or press **Send clipboard** in its notification.

**It disconnects after a while?** Some phones stop apps to save battery. Android settings, Apps, TekaDrop, Battery: choose **Unrestricted**.

## Send files

Open **Transfer**, drop files or folders, choose the device, press **Send**. The other side accepts. You can pause, continue and cancel on both sides. If the connection drops, TekaDrop continues by itself. Closing TekaDrop completely ends a transfer.

Received files are in your download folder. Nothing is ever overwritten: a second `photo.jpg` becomes `photo (2).jpg`.

To stop being asked for one device: **Devices**, **Accept its files without asking**.

## Copy here, paste there

Turn on **Share what I copy** under **Clipboard**, and choose the device. Do the same on the other one. Now text you copy on one can be pasted on the other.

**About passwords:** what password managers mark as secret stays on your computer, and so do card numbers and private keys. TekaDrop cannot recognize an ordinary password that you copy yourself. Turn sharing off for a moment from the icon next to the clock.

## Personal inbox

Write a note, paste a link, or save a piece of code. Words with `#` become tags. Choose a device next to **Send** to put a copy there. If it is off, it gets the copy when it comes back.

## The icon next to the clock

Closing the window leaves TekaDrop running, so things can still arrive. Right-click the icon to quit, or to stop sharing the clipboard. You can change this under **Settings**, **Startup**.

## If something does not work

| Problem | Try this |
|---|---|
| The devices do not see each other | Same network? Guest Wi-Fi often keeps devices apart. Is TekaDrop open on both? |
| "The other device cannot be reached" | Windows Security, Firewall, Allow an app: TekaDrop needs **private** ticked. Is your network set to private in Windows? |
| The clipboard is not shared | Sharing has to be on, and the other device allowed, on **both** sides |
| "Removed this device" | Someone pressed Remove there. Pair again |
| Slow | Use a cable or 5 GHz Wi-Fi |

## Your data

There is no account and no server. Notes, history and settings are only on your computer, and not encrypted there. Transfers between your devices are encrypted. **Settings**, **Privacy** deletes everything.

## Coming from NEXUS

TekaDrop is the new name of NEXUS. On a PC, quit NEXUS, install and open TekaDrop: your notes, clipboard list, history and settings are there. Then uninstall NEXUS. On the phone, install TekaDrop and remove NEXUS. Pair your devices once more.
