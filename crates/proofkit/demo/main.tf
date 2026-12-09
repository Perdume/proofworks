variable "timeout_ms" {
  type    = number
  default = 3e4
}

resource "aws_s3_bucket" "logs" {
  bucket = "example-logs"
  acl    = "public-read"
}
