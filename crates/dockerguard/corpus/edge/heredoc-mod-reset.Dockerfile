FROM a
RUN <<EOF${a:-b}
x
EOF${a:-b}
EOF
