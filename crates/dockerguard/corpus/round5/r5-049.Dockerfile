FROM alpine
COPY <<EOF /x
hello
EOF
COPY <<EOF /x
hello
EOF
RUN x
