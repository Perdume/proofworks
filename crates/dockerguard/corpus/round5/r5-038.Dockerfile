FROM alpine
   RUN echo indented
RUN echo a \ 
  && echo b
