class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.7/corten"
  version "0.0.7"
  sha256 "28333bcacc2b5b74a0d420992db2a517ad5a04fad25b1cc747e88f014a5c121c"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.7"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "b37868d29172b97abcc691aba5122cf08ccf8ac4ab20d6f7a54927cd910040b3"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "9ad07a51e8b03f46535e0e909a916b4079ca6605494c46e9edff5e5f634f3b45"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
