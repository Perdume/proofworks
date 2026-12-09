FROM alpine
RUN echo 'a\
b'
# comment
RUN echo hi
CMD ["a", "b",]
