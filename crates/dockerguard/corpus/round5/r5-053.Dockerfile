FROM alpine
CMD ["a", "b",]
RUN <<EOF
echo a
echo b
EOF
RUN dir C:\
