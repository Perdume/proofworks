FROM alpine
ENV a=1 b=2
RUN <<EOF
echo a
echo b
EOF
