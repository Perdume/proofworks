FROM alpine
ENV a=1 b=2
	RUN echo tab
RUN echo a \
  && echo b
