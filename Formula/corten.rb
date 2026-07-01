class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.25/corten"
  version "0.0.25"
  sha256 "58b290d48bae4b890dec88bcc3e38adce0ddfead031bf81dcf03aae9e07692d1"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.25"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "664fd2259126d87e4765f7823b7a746c2b69531700363ee81958f90060d228c1"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "20c61156329be7379f6cf9e400781567e09236135af26bdd5ab94518b703d467"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
