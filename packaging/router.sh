#!/bin/bash
# Run with ziglang 0.13.0 in the active Python environment.
set -eu
dir=${ROTOR_ROUTER_DIR:-$HOME/.cache/rotor-router}
if [ ! -d "$dir/.git" ]; then
 git clone --no-checkout https://github.com/mavlink-router/mavlink-router.git "$dir"
 git -C "$dir" checkout 5e38c7a32391a1ba75cde05c61825257ad617411
fi
cd "$dir"
test "$(git rev-parse HEAD)" = 5e38c7a32391a1ba75cde05c61825257ad617411
git submodule update --init --depth 1
echo '#define GIT_VERSION "5e38c7a"' > git_version.h
printf '#define VERSION "3"\n#define PACKAGE "mavlink-router"\n#define HAVE_WADDRESS_OF_PACKED_MEMBER 1\n#define HAVE_DECL_AIO_INIT 0\n' > config.h
python -m ziglang c++ -target aarch64-linux-musl -static -O2 -s -std=gnu++17 -I. -Isrc -Imodules/mavlink_c_library_v2/ardupilotmega -include config.h src/{autolog,binlog,dedup,endpoint,git_version,logendpoint,main,mainloop,pollable,timeout,ulog,tlog}.cpp src/common/{conf_file,log,util,xtermios}.cpp -o mavlink-routerd
