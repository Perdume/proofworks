FROM alpine
RUN echo \

  echo b
RUN echo a&&echo b
RUN <<EOF
echo a
echo b
EOF
