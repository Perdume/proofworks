FROM alpine
RUN echo a&&echo b
RUN echo a \
  && echo b
RUN <<-EOF
	echo a
EOF
