#!/usr/bin/env python3
"""The includeIf conditions probe.sh runs: every gitdir: path shape below
under each spelling of the keyword, plus onbranch: and hasconfig: ones."""
keywords = ["gitdir:", "gitdir/i:", "GitDir:", "gitdir :", "gitdir/I:",
            "Gitdir/i:", "gitdir: ", "gitdir"]
paths = ["", "/", "~", "~/", "~/work", "~/work/", "~/work/*", "~/work/**",
         "~/work/*/", "~/work/**/", "~/work/proj", "~/work/proj/",
         "~/work/proj/.git", "~/work/proj/.git/", "~/work/proj/.git/*",
         "~/work/proj/.git/**", "~/WORK/", "~/work/PROJ", "~/work/PROJ/",
         "~/work/proj/.GIT", "~/work/proj/.GIT/", "work", "work/", "work/*",
         "work/**", "proj", "proj/", "proj/*", ".git", ".git/", "*", "**", "*/",
         "*.git", "~/work/*.git", "~/work/**/.git", "~/work/[p]roj/",
         "~/work/[p]roj", "~/work/pro?/", "~/work/deep", "~/work/deep/",
         "~/work/deep/*", "~/work/deep/*/", "~/work/deep/**",
         "~/work/deep/x/proj/.git", "~/workother", "~/workother/",
         "~/work/bare.git", "~/work/plainbare", "~/work/bare.git/",
         "$HOME/work/", "~work/", "./", "./work", "./work/", "./work/*",
         "../", "~/work/proj/.git/.", "~/work/./proj/", "~/work//proj/",
         "~/work/proj//", " ~/work/", "~/work/ ", "\\~/work/"]
out = [k + p for k in keywords for p in paths]
for c in ["onbranch:master", "OnBranch:master", "onbranch :master",
          "onbranch: master", "onbranch:ma*", "onbranch:", "onbranch:main",
          "onbranch:master/", "onbranch:mast", "onbranch:*", "onbranch:**",
          "onbranch:refs/heads/master", "onbranch",
          "hasconfig:remote.*.url:https://example.com/**",
          "hasconfig:remote.*.url:https://example.com/*",
          "hasconfig:remote.*.url:*", "hasconfig:remote.*.url:**",
          "hasconfig:remote.origin.url:https://example.com/**",
          "hasconfig:remote.*.URL:https://example.com/**",
          "HasConfig:remote.*.url:https://example.com/**",
          "hasconfig:remote.*.pushurl:**", "hasconfig:remote.*.url :**",
          "hasconfig: remote.*.url:**", "hasconfig:remote.*.url: **",
          "hasconfig:remotes.*.url:**", "hasconfig:remote.*.url",
          "hasconfig:remote.*.url:", "gitdirx:~/work/", "git-dir:~/work/",
          "gitdir/x:~/work/", "onbranches:master", "condition", ""]:
    out.append(c)
print("\n".join(out))
