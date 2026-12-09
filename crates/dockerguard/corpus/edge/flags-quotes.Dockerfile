FROM a
RUN --mount="type=cache, target=/x" --x='a b' echo
