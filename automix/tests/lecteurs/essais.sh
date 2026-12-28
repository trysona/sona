#!/bin/sh
# Les essais, deux à la fois ; chaque résultat devient aussi une annotation, lisible sans télécharger le journal.
BANC=$1; C=$2; O=$3; PY=$4; HERE=$(cd "$(dirname "$0")" && pwd)
un() { n=$1; shift; "$@" > "$O/$n.log" 2>&1; "$PY" "$HERE/mesure.py" "$O/$n" >> "$O/$n.log" 2>&1; }
mkdir -p "$O"
un normal "$BANC" "$O/normal" "$C/rap1.m4a" "$C/rap2.m4a" --avant 60 & un attente "$BANC" "$O/attente" "$C/house1.m4a" "$C/house2.m4a" --avant 60 --attente & wait
# Comme un iPhone verrouillé : priorité « arrière-plan », petits cœurs, disque ralenti.
un fond taskpolicy -b "$BANC" "$O/fond" "$C/rap1.m4a" "$C/rap2.m4a" --avant 60 & un fondu "$BANC" "$O/fondu" "$C/trap2.m4a" "$C/dnb1.m4a" --avant 60 & wait
# Tempos éloignés : la dernière mesure tourne, puis le second titre tombe sur son premier temps.
un boucle "$BANC" "$O/boucle" "$C/dnb1.m4a" "$C/house2.m4a" --avant 60 &
# Album dans l'ordre, puis analyse pas prête à temps : le second titre doit partir à la dernière note, sans blanc.
un album "$BANC" "$O/album" "$C/rap1.m4a" "$C/rap2.m4a" --avant 25 --album & wait
un tard "$BANC" "$O/tard" "$C/house1.m4a" "$C/rap2.m4a" --avant 13 --tard
for n in normal attente fond fondu boucle album tard; do cat "$O/$n.log"; "$PY" - "$n" "$O/$n.log" <<'P'
import sys
t = open(sys.argv[2]).read()[-3500:]
print(f"::notice title={sys.argv[1]}::" + t.replace("%", "%25").replace("\r", "").replace("\n", "%0A"))
P
done
