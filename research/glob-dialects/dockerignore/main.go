// Prints the files `docker build` sends to the builder for a context directory:
// the context's .dockerignore is read with moby/patternmatcher's ignorefile
// (as BuildKit's dockerui frontend does) and the directory is walked through
// tonistiigi/fsutil's FilterFS with those ExcludePatterns (as BuildKit's
// filesync does on the client). Versions: go.mod (the ones BuildKit pins).
//
//	go run . DIR
package main

import (
	"context"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"

	"github.com/moby/patternmatcher/ignorefile"
	"github.com/tonistiigi/fsutil"
)

func main() {
	dir := os.Args[1]
	var excludes []string
	if f, err := os.Open(filepath.Join(dir, ".dockerignore")); err == nil {
		excludes, err = ignorefile.ReadAll(f)
		f.Close()
		if err != nil {
			fmt.Println("error:", err)
			os.Exit(1)
		}
	}
	base, err := fsutil.NewFS(dir)
	if err != nil {
		fmt.Println("error:", err)
		os.Exit(1)
	}
	filtered, err := fsutil.NewFilterFS(base, &fsutil.FilterOpt{ExcludePatterns: excludes})
	if err != nil {
		fmt.Println("error:", err)
		os.Exit(1)
	}
	err = filtered.Walk(context.Background(), "", func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if !entry.IsDir() {
			fmt.Println(filepath.ToSlash(path))
		}
		return nil
	})
	if err != nil {
		fmt.Println("error:", err)
		os.Exit(1)
	}
}
