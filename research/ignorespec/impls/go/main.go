// Go implementations, one JSON line per (impl, case) on stdout.
//
//	go run . OUTDIR/manifest.jsonl > out_go.jsonl
//
// single-list (top .gitignore only):
//
//	go-git matcher   plumbing/format/gitignore ParsePattern + NewMatcher, checking
//	                 each directory on the way down like git
//	sabhiram         github.com/sabhiram/go-gitignore CompileIgnoreLines + MatchesPath
//
// whole repository (every case):
//
//	go-git status    Worktree.Status() with the global excludes loaded
//	                 (gitignore.LoadGlobalPatterns): untracked files that Status
//	                 does not list are the ignored ones
//	git-pkgs         github.com/git-pkgs/gitignore NewFromDirectory + MatchPath
//	                 (global excludes, info/exclude, every .gitignore)
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"sort"
	"strings"

	"github.com/go-git/go-billy/v5/osfs"
	git "github.com/go-git/go-git/v5"
	gg "github.com/go-git/go-git/v5/plumbing/format/gitignore"
	gpk "github.com/git-pkgs/gitignore"
	sab "github.com/sabhiram/go-gitignore"
)

type C struct {
	ID        string   `json:"id"`
	Dir       string   `json:"dir"`
	Home      string   `json:"home"`
	Files     []string `json:"files"`
	Single    bool     `json:"single"`
	Gitignore *string  `json:"gitignore"`
}

func lines(s string) []string { return strings.Split(strings.TrimSuffix(s, "\n"), "\n") }

func gogitMatcher(c C) []string {
	var ps []gg.Pattern
	for _, p := range lines(*c.Gitignore) {
		if !strings.HasPrefix(p, "#") && strings.TrimSpace(p) != "" {
			ps = append(ps, gg.ParsePattern(p, nil))
		}
	}
	m := gg.NewMatcher(ps)
	var r []string
	for _, f := range c.Files {
		seg := strings.Split(f, "/")
		ign := false
		for i := 1; i <= len(seg) && !ign; i++ {
			ign = m.Match(seg[:i], i < len(seg))
		}
		if ign {
			r = append(r, f)
		}
	}
	return r
}

func sabhiram(c C) []string {
	g := sab.CompileIgnoreLines(lines(*c.Gitignore)...)
	var r []string
	for _, f := range c.Files {
		if g.MatchesPath(f) {
			r = append(r, f)
		}
	}
	return r
}

func gogitStatus(c C) ([]string, error) {
	repo, err := git.PlainOpen(c.Dir)
	if err != nil {
		return nil, err
	}
	wt, err := repo.Worktree()
	if err != nil {
		return nil, err
	}
	global, _ := gg.LoadGlobalPatterns(osfs.New("/"))
	wt.Excludes = append(wt.Excludes, global...)
	st, err := wt.Status()
	if err != nil {
		return nil, err
	}
	var r []string
	for _, f := range c.Files {
		if _, listed := st[f]; !listed {
			r = append(r, f)
		}
	}
	return r, nil
}

func gitpkgs(c C) []string {
	m := gpk.NewFromDirectory(c.Dir)
	var r []string
	for _, f := range c.Files {
		if m.MatchPath(f, false) {
			r = append(r, f)
		}
	}
	return r
}

func emit(impl, id string, res []string, err error) {
	out := map[string]any{"impl": impl, "id": id}
	if err != nil {
		out["error"] = err.Error()
	} else {
		if res == nil {
			res = []string{}
		}
		sort.Strings(res)
		out["ignored"] = res
	}
	b, _ := json.Marshal(out)
	fmt.Println(string(b))
}

func safe(f func() ([]string, error)) (r []string, err error) {
	defer func() {
		if e := recover(); e != nil {
			err = fmt.Errorf("panic: %v", e)
		}
	}()
	return f()
}

func main() {
	f, _ := os.Open(os.Args[1])
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<24)
	for sc.Scan() {
		var c C
		if err := json.Unmarshal(sc.Bytes(), &c); err != nil {
			panic(err)
		}
		os.Setenv("HOME", c.Home)
		if c.Single {
			r, err := safe(func() ([]string, error) { return gogitMatcher(c), nil })
			emit("go-git matcher", c.ID, r, err)
			r, err = safe(func() ([]string, error) { return sabhiram(c), nil })
			emit("sabhiram", c.ID, r, err)
		}
		r, err := safe(func() ([]string, error) { return gogitStatus(c) })
		emit("go-git status", c.ID, r, err)
		r, err = safe(func() ([]string, error) { return gitpkgs(c), nil })
		emit("git-pkgs/gitignore", c.ID, r, err)
	}
}
