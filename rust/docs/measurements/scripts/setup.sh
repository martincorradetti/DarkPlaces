#!/bin/bash
# setup.sh: gets Xonotic 0.8.6 from GitLab into $X, and compiles its programs, four maps and the
# libraries that replace drawing. About 2.5 GB to download, 10 GB on disk, 30 minutes with 4 cores.
# Needs: cmake g++ make libxml2-dev libglib2.0-dev libpng-dev libjpeg-dev zlib1g-dev perl zip git
set -e
here=$(cd "$(dirname "$0")" && pwd)
: "${X:?set X to an empty directory for the game, the engines and the results}"
case $X in /*) ;; *) echo "X has to be an absolute path"; exit 1;; esac
mkdir -p "$X"/{dl,base/data,bin,s,out}; cd "$X"
for r in xonotic-data.pk3dir xonotic-maps.pk3dir gmqcc netradiant; do
  # GitLab sometimes answers 429 (too many requests): wait a few minutes and start this again
  [ -s dl/$r.tgz ] || { curl -fsSL "https://gitlab.com/xonotic/$r/-/archive/xonotic-v0.8.6/$r-xonotic-v0.8.6.tar.gz" -o dl/$r.part; mv dl/$r.part dl/$r.tgz; }
done
unpack() { [ -d "$2" ] || { rm -rf "$2.part"; mkdir -p "$2.part"; tar xzf dl/$1.tgz -C "$2.part" --strip-components=1; mv "$2.part" "$2"; }; }
unpack xonotic-data.pk3dir base/data/xonotic-data.pk3dir
unpack xonotic-maps.pk3dir base/data/xonotic-maps.pk3dir
unpack gmqcc gm
unpack netradiant nr
[ -x gm/gmqcc ] || make -j4 -C gm gmqcc
[ -s base/data/xonotic-data.pk3dir/csprogs.dat ] || make -j4 -C base/data/xonotic-data.pk3dir/qcsrc QCC="$X/gm/gmqcc"
if [ ! -x nrb/q3map2 ]; then
  cmake -S nr -B nrb -DCMAKE_BUILD_TYPE=Release -DBUILD_RADIANT=OFF -DBUILD_TOOLS=ON -DBUNDLE_LIBRARIES=OFF -DDOWNLOAD_GAMEPACKS=OFF
  cmake --build nrb -j4 --target q3map2
fi
cp "$here"/*.cfg s/
gcc -shared -fPIC -O2 -o s/frames.so "$here"/frames.c -ldl
map() { # name, options for -bsp, options for -light. -fast makes the light less exact, but quick
  m=base/data/xonotic-maps.pk3dir/maps/$1; q="nrb/q3map2 -threads 4 -game xonotic -fs_basepath $X/base -fs_game data -fs_nohomepath"
  [ -s $m.bsp ] && [ -e $m.done ] && return
  $q -bsp -meta $2 $m.map > s/$1.log; $q -vis $m.map >> s/$1.log; $q -light -fast $3 $m.map >> s/$1.log; touch $m.done; echo "compiled $1"
}
map stormkeep "" "-sRGB"
map afterslime "" "-sRGB"
map runningmanctf "-samplesize 6" "-sRGB"
map leave_em_behind "-samplesize 8 -minsamplesize 4" "-sRGB"
echo "ready: $X"
