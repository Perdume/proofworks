FROM alpine:3.20
RUN apk add --no-cache curl
RUN <<-EOF
	echo setup
	USER 1000
	echo done
EOF
CMD ["/bin/sh"]
