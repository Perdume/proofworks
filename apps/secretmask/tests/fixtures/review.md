Notes from the review of the deploy fix (mail thread and the diff, pasted as they came)

On Tue, 8 Dec 2026, deploy-bot wrote:
> The new deploy key is below, please add it to the runner.
>
{{pem-quote:21}}
>
> Thanks

diff --git a/config/deploy.env b/config/deploy.env
--- a/config/deploy.env
+++ b/config/deploy.env
@@ -1,3 +1,4 @@
 NODE_ENV=production
-GITHUB_TOKEN=ghp_xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
+GITHUB_TOKEN={{github:22}}
diff --git a/config/deploy.key b/config/deploy.key
new file mode 100644
--- /dev/null
+++ b/config/deploy.key
@@ -0,0 +1,9 @@
{{pem-diff:23}}

docker compose logs:
{{pem-log:24}}
web-1  | key loaded

The key file starts with -----BEGIN PRIVATE KEY----- and holds the key, like this one:

{{pem:25}}

pypi-upload-token={{pypi:26}}
Old docs example: -----BEGIN RSA PRIVATE KEY-----
<your key here>
-----END RSA PRIVATE KEY-----
