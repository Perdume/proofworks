package main

import (
	"fmt"

	"example.com/local"
	"github.com/google/uuid"
	"golang.org/x/mod/semver"
	"golang.org/x/text/language"
	"rsc.io/quote"
)

func main() { fmt.Println(uuid.New(), language.English, semver.Max("v1", "v2"), quote.Hello(), local.X) }
