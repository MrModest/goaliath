# Goaliath for Android

A companion app whose main part is a home-screen widget that shows Goaliath Focus. The app itself is a settings screen. It talks to your Goaliath server over the REST API in [docs/API.md](../../docs/API.md) and needs no server changes. The server has no auth, so use it on a network you trust.

Kotlin, Jetpack Glance for the widget, Compose for the screens, WorkManager for background refreshes and DataStore for settings. minSdk is 31 (Android 12).

## Build

You need JDK 21 and the Android SDK. Point Gradle at the SDK with `ANDROID_HOME`, or with a `local.properties` file in this folder (it is gitignored, so don't commit it):

```properties
sdk.dir=/path/to/Android/Sdk
```

Then, from `apps/android`:

```sh
./gradlew lint test assembleDebug
```

The APK is at `app/build/outputs/apk/debug/app-debug.apk`. Gradle downloads the compile SDK platform (37.2) on first build when the SDK licenses are accepted. CI runs the same command in the `android` job.

## Release APKs

The release workflow builds, signs, and verifies `goaliath-android-<tag>.apk` and attaches it to the GitHub release alongside the CLI binaries and their shared `SHA256SUMS` file.

The release signing credentials are stored in `apps/android/secrets.sops.yml`. From the repository root, edit them with `sops apps/android/secrets.sops.yml`. Before merging a change that triggers a release, upload the four credentials to the GitHub repository.

```sh
for k in ANDROID_KEYSTORE_BASE64 ANDROID_KEY_ALIAS ANDROID_KEYSTORE_PASSWORD ANDROID_KEY_PASSWORD; do
  sops -d --extract "[\"$k\"]" apps/android/secrets.sops.yml | gh secret set "$k" --repo MrModest/goaliath
done
```

Keep a secure backup of the keystore and passwords so future APKs can update existing installations.

Running `./gradlew assembleRelease` locally without signing credentials produces an unsigned APK.

## Install

Install the debug APK with `adb install app/build/outputs/apk/debug/app-debug.apk`, or copy it to the phone and open it. Then:

1. Open Goaliath and enter the server address, such as `http://your-server:3000`. A missing scheme means `http://`. **Test and save** fetches Focus once and saves the address only when that works.
2. Long-press the home screen, open Widgets, and add **Goaliath**. It suits a large size, about 4 × 5 cells.

On Android 17, grant Nearby devices access when you tap **Test and save** to connect to a server on your local network.

The app allows plain HTTP because the server usually runs on a home network without TLS.

## Widget

Each widget saves its own environment and realm. Tap the filter button in the header to choose them. The realm limits Focus and task search. Choose **All realms** to see tasks from every realm. If the selected realm is deleted or its prefix changes, the widget switches to All realms and shows a notice.

- The header shows the realm prefix, the server's date and the number of open Due and Pinned steps. The round button refreshes now.
- The list scrolls between the fixed header and footer: **Due**, **Routines today** and **Pinned**, with the same rules as Focus in the web app.
- Tap a step's circle to cycle todo → wip → done → skip, as in the web app. Tap the rest of the row to open the step sheet. Tap a task header to open the task in the browser.
- Routines show an empty circle when open. Tap it to mark today done, or × to mark it failed. A ticked routine shows a filled check and "08:15 · undo"; undo clears the tick.
- **+ Add** opens Quick Add. For a step, choose a task and optionally set environments, a due date or a Focus pin. The sheet remembers the last task used. For a new top-level task, select **New task**. A scoped widget supplies the realm. With **All realms**, choose a realm before sending.
- Changes show at once, then go to the server, then the widget refreshes. It also refreshes every 30 minutes. When the server can't be reached, the widget keeps the last data and the footer says "Offline · updated 09:41".

## Step sheet

Tapping a step row opens a translucent activity drawn as a bottom sheet over the home screen, because a widget can't show a sheet itself. Swipe the handle down or tap above the sheet to close it. It has:

- The task's breadcrumb and key. Tap it to open the task in the browser. The ⋮ menu has Skip step, Pin or Unpin, Delete step (with a confirmation) and Open in Goaliath.
- The status circle and the step text. Tap the circle to cycle the status, or the text to edit it; the edit saves on Done or when the field loses focus.
- Environment (pick any of the server's environments), Due (a date picker with Clear) and Focus pin (tap to toggle).
- Quick chips: Today and Tomorrow set the due date, Skip sets the status, and Move… moves the step to another task found by task search or key.
- The task's steps. Tap one to switch the sheet to it, or its circle to cycle it in place. **+ Add step** adds a step to the task.
- A comment box at the bottom that comments on the task.

Every change shows in the sheet first, then goes to the server. If the server refuses it, the sheet reverts it and shows the error. The widget refreshes after each change and when the sheet closes.

The `ph_*` drawables are [Phosphor](https://phosphoricons.com) icons (regular weight), under the license in [phosphor-license.txt](phosphor-license.txt).
