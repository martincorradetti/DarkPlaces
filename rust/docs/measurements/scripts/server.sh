#!/bin/bash
# server.sh ENGINE PORT CHANGES: a dedicated server changes between two maps. After each load: its memory
# (VmRSS and VmData in KB) in $X/out/server-ENGINE/rss, and the engine's pools in log.
: "${X:?}"; o=$X/out/server-$1; rm -rf $o; mkdir -p $o/user/data; mkfifo $o/in; cd "$X/base"
case $X in /*) ;; *) echo "X has to be an absolute path"; exit 1;; esac
"$X/bin/$1" -xonotic -basedir "$X/base" -userdir $o/user +port $2 +sv_public 0 +bot_join_empty 1 +map stormkeep \
  +g_playerstats_gamereport_uri '""' < $o/in > $o/log 2>&1 & p=$!
exec 7> $o/in; sleep 20; m=(stormkeep afterslime)
for i in $(seq 0 $(($3-1))); do
  echo "echo LOAD $i; map ${m[$((i%2))]}" >&7
  for k in $(seq 300); do sleep 0.2; [ $(grep -ac "^Server spawned" $o/log) -ge $((i+2)) ] && break; kill -0 $p || break 2; done
  sleep 1.5; echo "echo MARK $i; memlist; echo ENDMARK $i" >&7; sleep 0.4
  echo "$i $(awk '/VmRSS|VmData/{printf "%s ",$2}' /proc/$p/status)" >> $o/rss
done
echo memstats >&7; sleep 1; echo quit >&7; sleep 3; kill $p 2>/dev/null; wait $p; echo "$1 ended with $?"; rm -rf $o/user
