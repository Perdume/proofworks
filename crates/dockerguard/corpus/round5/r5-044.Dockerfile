FROM alpine
RUN <<EOF
echo a
echo b
EOF
CMD ["a", "b",]
RUN echo a&&echo b
