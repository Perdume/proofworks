FROM alpine
HEALTHCHECK --interval=5s CMD x
RUN echo a \
  && echo b
RUN echo \

  echo b
