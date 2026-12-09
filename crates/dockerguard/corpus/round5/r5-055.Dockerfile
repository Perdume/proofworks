FROM alpine
	RUN echo tab
RUN echo a&&echo b
COPY <<EOF /x
hello
EOF
