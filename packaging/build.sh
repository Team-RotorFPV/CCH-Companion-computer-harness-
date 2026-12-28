#!/bin/bash
set -eu
cd "$(dirname "$0")/.."
arch=${1:-arm64}
case "$arch" in
 arm64) target=aarch64-unknown-linux-musl;export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld;;
 amd64) target=x86_64-unknown-linux-musl;export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld;;
 *) exit 2;;
esac
if [ "$arch" = arm64 ] && ! command -v aarch64-linux-musl-gcc >/dev/null; then
 export CC_aarch64_unknown_linux_musl="$PWD/packaging/arm-cc"
fi
cargo build --locked --release --target "$target"
stage=$(mktemp -d)
chmod 755 "$stage"
trap 'rm -rf -- "$stage"' EXIT
install -Dm755 "${CARGO_TARGET_DIR:-target}/$target/release/rotor" "$stage/usr/bin/rotor"
install -Dm755 packaging/rotor-host "$stage/usr/sbin/rotor-host"
install -Dm644 packaging/rotor.service "$stage/lib/systemd/system/rotor.service"
install -Dm644 README.md "$stage/usr/share/doc/rotor/README.md"
install -Dm644 packaging/ArduPilot-COPYING.txt "$stage/usr/share/doc/rotor/ArduPilot-COPYING.txt"
install -Dm644 packaging/THIRD-PARTY "$stage/usr/share/doc/rotor/copyright"
for f in src/vendor/*-LICENSE; do install -Dm644 "$f" "$stage/usr/share/doc/rotor/${f##*/}"; done
for f in examples/*; do install -Dm644 "$f" "$stage/usr/share/doc/rotor/$f"; done
install -Dm755 packaging/program.py "$stage/usr/bin/rotor-program"
install -Dm755 packaging/archive.py "$stage/usr/bin/rotor-archive"
install -Dm755 packaging/host.py "$stage/usr/lib/rotor/host.py"
for f in packaging/rotor-host.socket packaging/rotor-host@.service packaging/rotor-recovery.*; do install -Dm644 "$f" "$stage/lib/systemd/system/${f##*/}"; done
if [ "$arch" = arm64 ]; then
  router=${ROTOR_ROUTER_DIR:-$HOME/.cache/rotor-router}
  install -Dm755 "$router/mavlink-routerd" "$stage/usr/lib/rotor/mavlink-routerd"
  install -Dm644 "$router/LICENSE" "$stage/usr/share/doc/rotor/router-LICENSE"
fi
mkdir -p "$stage/DEBIAN" dist
cat > "$stage/DEBIAN/control" <<EOF
Package: rotor
Version: 0.6.2
Architecture: $arch
Maintainer: Rotor development <rotor@localhost>
Depends: adduser, systemd, bash, python3
Recommends: iproute2
Suggests: network-manager
Description: Local companion profile manager for ArduPilot
 Includes a private router build on arm64.
EOF
cat > "$stage/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = configure ]; then
 getent passwd rotor-svc >/dev/null || adduser --system --group --home /var/lib/rotor --no-create-home rotor-svc
 if [ -d /run/systemd/system ]; then
   systemctl daemon-reload
   systemctl enable --now rotor-host.socket rotor-recovery.timer
   if [ -z "$2" ]; then systemctl enable --now rotor.service; fi
 fi
fi
EOF
cat > "$stage/DEBIAN/prerm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = remove ] && [ -d /run/systemd/system ]; then systemctl disable --now rotor.service rotor-host.socket rotor-recovery.timer; fi
EOF
chmod 755 "$stage/DEBIAN/postinst" "$stage/DEBIAN/prerm"
dpkg-deb --root-owner-group -Zxz --build "$stage" "dist/rotor_0.6.2_$arch.deb"
(cd dist && sha256sum "rotor_0.6.2_$arch.deb" > "rotor_0.6.2_$arch.deb.sha256")
