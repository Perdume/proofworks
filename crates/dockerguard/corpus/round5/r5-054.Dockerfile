FROM alpine
RUN <<EOF
echo a
echo b
EOF
ONBUILD RUN echo x
RUN x
