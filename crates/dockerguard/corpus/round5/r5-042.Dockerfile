FROM alpine
RUN echo a \
  echo b
FROM scratch
COPY . .
RUN echo \

  echo b
