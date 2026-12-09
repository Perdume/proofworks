FROM alpine
RUN echo \

  echo b
RUN echo a # not a comment
LABEL "a"='b'
