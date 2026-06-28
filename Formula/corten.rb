class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.9/corten"
  version "0.0.9"
  sha256 "28333bcacc2b5b74a0d420992db2a517ad5a04fad25b1cc747e88f014a5c121c"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.9"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "f20d0a3c32bd902677f01097c944a680febb4344f2d7d17ab6497836f2903606"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "fe41b60250ae6dbc3a66ed5159b83e469ccccc63e862919a183f6724892563e2"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
