FROM alpine
RUN <<EOF
echo a
echo b
EOF
FROM alpine AS build
FROM build
CMD ["a" "b"]
