#!/usr/bin/env bash
# Build the Reders Android APK.
#
#   android/build.sh                 # arm64 phones (release)
#   android/build.sh --abi all       # arm64 + x86_64 (emulator)
#   android/build.sh --install       # also install & launch on the connected phone (adb)
#
# Needs: rustup targets (aarch64-linux-android, x86_64-linux-android), Android SDK
# (build-tools + a platform), NDK, and a JDK (Android Studio's bundled one works).
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(dirname "$HERE")"
ABI="arm64"
INSTALL=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --abi) ABI="$2"; shift 2 ;;
    --install) INSTALL=1; shift ;;
    *) echo "unknown option: $1" >&2; exit 1 ;;
  esac
done

SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
NDK="${ANDROID_NDK_HOME:-$(ls -d "$SDK"/ndk/* 2>/dev/null | sort -V | tail -1)}"
BT="$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)"
PLATFORM="$(ls -d "$SDK"/platforms/android-* | sort -V | tail -1)"
if [[ -z "${JAVA_HOME:-}" ]]; then
  for j in "$HOME/android-studio/jbr" /opt/android-studio/jbr /usr/lib/jvm/default; do
    [[ -x "$j/bin/java" ]] && export JAVA_HOME="$j" && break
  done
fi
[[ -n "${JAVA_HOME:-}" ]] && export PATH="$JAVA_HOME/bin:$PATH"
TC="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
API=26

case "$ABI" in
  arm64) ABIS=(arm64-v8a) ;;
  x86_64) ABIS=(x86_64) ;;
  all) ABIS=(arm64-v8a x86_64) ;;
  *) echo "--abi must be arm64, x86_64 or all" >&2; exit 1 ;;
esac

OUT="$ROOT/target/android"
mkdir -p "$OUT"

# PDFium (PDF rendering on Android): prebuilt from github.com/bblanchon/pdfium-binaries
fetch_pdfium() {
  local abi="$1" name
  case "$abi" in arm64-v8a) name=android-arm64 ;; x86_64) name=android-x64 ;; esac
  local dir="$HERE/pdfium/$abi"
  if [[ ! -f "$dir/libpdfium.so" ]]; then
    echo "• downloading PDFium for $abi"
    mkdir -p "$dir"
    curl -fsSL "https://github.com/bblanchon/pdfium-binaries/releases/latest/download/pdfium-$name.tgz" | tar xz -C "$dir" lib/libpdfium.so --strip-components=1
  fi
}

for abi in "${ABIS[@]}"; do
  case "$abi" in
    arm64-v8a) triple=aarch64-linux-android ;;
    x86_64) triple=x86_64-linux-android ;;
  esac
  env_triple="${triple//-/_}"
  upper="$(echo "$env_triple" | tr a-z A-Z)"
  export "CARGO_TARGET_${upper}_LINKER=$TC/${triple}${API}-clang"
  export "CC_${env_triple}=$TC/${triple}${API}-clang"
  export "AR_${env_triple}=$TC/llvm-ar"
  echo "• compiling for $abi"
  cargo build --manifest-path "$ROOT/Cargo.toml" -p reders-android --release --target "$triple"
  fetch_pdfium "$abi"
done

echo "• packaging"
STAGE="$OUT/stage"
rm -rf "$STAGE" && mkdir -p "$STAGE"
"$BT/aapt2" compile --dir "$HERE/res" -o "$STAGE/res.zip"
"$BT/aapt2" link -o "$STAGE/base.apk" --manifest "$HERE/AndroidManifest.xml" -I "$PLATFORM/android.jar" "$STAGE/res.zip"

for abi in "${ABIS[@]}"; do
  case "$abi" in arm64-v8a) triple=aarch64-linux-android ;; x86_64) triple=x86_64-linux-android ;; esac
  mkdir -p "$STAGE/lib/$abi"
  cp -f "$ROOT/target/$triple/release/libreders_android.so" "$STAGE/lib/$abi/"
  cp -f "$HERE/pdfium/$abi/libpdfium.so" "$STAGE/lib/$abi/"
done
python3 - "$STAGE" <<'PY'
import sys, zipfile, pathlib
stage = pathlib.Path(sys.argv[1])
with zipfile.ZipFile(stage / "base.apk", "a", zipfile.ZIP_DEFLATED) as z:
    for so in sorted((stage / "lib").rglob("*.so")):
        z.write(so, so.relative_to(stage).as_posix())
PY

"$BT/zipalign" -f -p 4 "$STAGE/base.apk" "$STAGE/aligned.apk"

KS="$HOME/.android/debug.keystore"
if [[ ! -f "$KS" ]]; then
  echo "• creating debug keystore"
  mkdir -p "$(dirname "$KS")"
  keytool -genkeypair -keystore "$KS" -storepass android -keypass android -alias androiddebugkey \
    -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US" >/dev/null
fi
APK="$OUT/reders.apk"
"$BT/apksigner" sign --ks "$KS" --ks-pass pass:android --key-pass pass:android --out "$APK" "$STAGE/aligned.apk"
rm -f "$APK.idsig"
echo "✓ $APK ($(du -h "$APK" | cut -f1))"

if [[ $INSTALL == 1 ]]; then
  adb install -r "$APK"
  adb shell am start -n dev.reders.app/android.app.NativeActivity
fi
