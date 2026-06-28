class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.8/corten"
  version "0.0.8"
  sha256 "28333bcacc2b5b74a0d420992db2a517ad5a04fad25b1cc747e88f014a5c121c"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.8"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "1fc1d4ad52e37de0af484c8ddfdb1e607a529f9fac331227cdcdc3962309e58e"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "a40a1022025e3b617df36d01097c1d991462b0d5ec989bc2f89fa1d364f1c1bf"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
