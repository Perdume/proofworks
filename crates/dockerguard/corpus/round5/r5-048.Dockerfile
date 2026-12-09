FROM alpine
RUN <<-EOF
	echo a
EOF
SHELL ["/bin/sh","-c"]
RUN echo a&&echo b
