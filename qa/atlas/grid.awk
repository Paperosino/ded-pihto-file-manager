# Validate the entire measurement, including non-indexed draw calls.
/^ATLAS frame=/ {
    if ($0 !~ /^ATLAS frame=[0-9]+ draw=[0-9]+ indexed=[0-9]+ total=[0-9]+$/) bad = 1
    split($2, f, "=")
    split($3, d, "=")
    split($4, i, "=")
    split($5, t, "=")
    ++frames
    if (f[2] != frames || t[2] < 1 || t[2] != d[2] + i[2] || reports) bad = 1
    if (t[2] > peak) peak = t[2] + 0
}
/ATLAS_GRID / {
    ++reports
    if ($0 !~ /ATLAS_GRID delegates=2 captions=2 peak=[1-9][0-9]*$/) bad = 1
    split($NF, p, "=")
    if (p[2] != peak) bad = 1
}
END {
    if (bad || reports != 1 || frames < 10 || (limit && peak > limit)) exit 1
}
