FROM alpine:3.20
RUN apk add --no-cache curl
RUN <<EOF
echo "setting up"
echo "done"
EOF
CMD ["/bin/sh"]
