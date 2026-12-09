FROM alpine
	RUN echo tab
FROM alpine AS build
FROM build
# comment
RUN echo hi
