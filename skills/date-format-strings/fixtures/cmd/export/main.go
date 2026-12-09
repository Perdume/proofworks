package main

import (
	"fmt"
	"time"
)

func main() {
	fmt.Println("export-" + time.Now().Format("2006-01-02T15:04:05Z") + ".csv")
}
