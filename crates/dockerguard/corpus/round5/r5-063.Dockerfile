FROM alpine
run echo lower
RUN <<-EOF
	echo a
EOF
RUN echo "a  b"
