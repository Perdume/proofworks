FROM a
RUN <<${a//x/y}
x
${a/x/y}
