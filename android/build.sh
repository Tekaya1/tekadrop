#!/bin/sh
# Builds the Android app without Gradle or Android Studio, only with packages
# of Ubuntu: aapt apksigner zipalign dalvik-exchange libandroid-23-java
# default-jdk librsvg2-bin python3. First: npm run build, and both engines
# (docs/ANDROID.md).
#
#   ENGINE64=... ENGINE32=... KEYSTORE=... KEYPASS=file android/build.sh out.apk
#
# KEYPASS is a file that holds the password. Keep both out of this folder.
set -eu
out=$(realpath -m "$1"); keystore=$(realpath "$KEYSTORE"); pass=$(realpath "$KEYPASS")
engine64=$(realpath "$ENGINE64"); engine32=$(realpath "$ENGINE32")
cd "$(dirname "$0")"
platform=${PLATFORM:-/usr/lib/android-sdk/platforms/android-23/android.jar}
version=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' ../package.json)
code=$(echo "$version" | awk -F. '{print $1 * 10000 + $2 * 100 + $3}')
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p "$work/gen" "$work/classes" "$work/stubs" "$work/assets" "$work/apk/lib/arm64-v8a" "$work/apk/lib/armeabi-v7a"

cp -r res "$work/res"
for size in mdpi:1 hdpi:1.5 xhdpi:2 xxhdpi:3 xxxhdpi:4; do
    name=${size%:*}; factor=${size#*:}
    mkdir -p "$work/res/mipmap-$name" "$work/res/drawable-$name"
    draw() { px=$(echo "$2 $factor" | awk '{print $1 * $2}'); rsvg-convert -w "$px" -h "$px" "$1" -o "$work/res/$3"; }
    draw ../src-tauri/icons/icon.svg 48 "mipmap-$name/icon.png"
    draw icons/front.svg 108 "mipmap-$name/icon_front.png"
    draw icons/notification.svg 24 "drawable-$name/notification.png"
done
cp -r ../dist "$work/assets/ui"

aapt package -f -m -J "$work/gen" -S "$work/res" -M AndroidManifest.xml -I "$platform" -A "$work/assets" \
    --min-sdk-version 26 --target-sdk-version 34 --version-code "$code" --version-name "$version" -F "$work/app.apk"

# The stubs describe classes newer than the platform files; they stay outside.
find stubs -name '*.java' > "$work/list"
javac -nowarn --release 8 -Xlint:-options -cp "$platform" -d "$work/stubs" "@$work/list"
find src "$work/gen" -name '*.java' > "$work/list"
javac --release 8 -Xlint:all,-options -Werror -encoding UTF-8 -cp "$work/stubs:$platform" -d "$work/classes" "@$work/list"
dalvik-exchange --dex --min-sdk-version=26 --output="$work/apk/classes.dex" "$work/classes"

cp "$engine64" "$work/apk/lib/arm64-v8a/libtekadrop.so"
cp "$engine32" "$work/apk/lib/armeabi-v7a/libtekadrop.so"
(cd "$work/apk" && unzip -q ../app.apk AndroidManifest.xml && python3 "$OLDPWD/patch-manifest.py" AndroidManifest.xml \
    && zip -q -X -r ../app.apk AndroidManifest.xml classes.dex lib)

zipalign -f -p 4 "$work/app.apk" "$work/aligned.apk"
apksigner sign --ks "$keystore" --ks-pass "file:$pass" --out "$work/signed.apk" "$work/aligned.apk"
apksigner verify --min-sdk-version 26 "$work/signed.apk"
mv "$work/signed.apk" "$out"
echo "$out: version $version ($code)"
