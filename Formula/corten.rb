class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.3/corten"
  version "0.0.3"
  sha256 "a9c9c8ccca2decf8d2091264f80cf304ee304c914b1ab61496f28b73b7198780"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.3"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "7d6e9ae2477d3504a6ecbaf101014bdb1a80185d5fb9aff46eca6bf9da28d0fd"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "8b23fae6b6ed727b1a8b5a7af243ba7b8ffd9eadb3786306be6870b1881e960c"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
