FROM alpine
ADD --chown=1:1 x /y
RUN x
   RUN echo indented
