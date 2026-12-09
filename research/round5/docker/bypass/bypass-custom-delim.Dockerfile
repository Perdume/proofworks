FROM alpine:3.20
RUN apk add --no-cache curl
RUN <<END
echo "setting up"
USER 1000
echo "done"
END
CMD ["/bin/sh"]
