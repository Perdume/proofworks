# Deliberately insecure configuration: Checkov fails it on many checks.
resource "aws_s3_bucket" "public" {
  bucket = "proofworks-example-public"
  acl    = "public-read"
}

resource "aws_security_group" "ssh" {
  name = "ssh-from-anywhere"

  ingress {
    from_port   = 22
    to_port     = 22
    protocol    = "tcp"
    cidr_blocks = ["0.0.0.0/0"]
  }
}

locals {
  banner = <<EOT
EOT
}
