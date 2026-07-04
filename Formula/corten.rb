class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.50/corten"
  version "0.0.50"
  sha256 "943ab1866b21ac70d8b49eb4930410c7f0d2717c1f59a1d4a6f1df6ac6783a50"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.50"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "9c7cbde3acb33dcc2e1304efb728b5226217b20016d5c6043b58bfcd4704afdd"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "a3b0639c834b509f2297835f0c5568bba5bb2d7b3a933d154ff7c014c6b07a12"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
