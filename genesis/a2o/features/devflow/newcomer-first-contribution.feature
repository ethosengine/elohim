@devflow @wip @concern:newcomer-first-contribution
Feature: A newcomer goes from nothing to a first contribution
  Dana is a web developer who has just heard of the project, whose source is public on GitHub. She has
  an Ubuntu laptop with git, curl and her own GitHub account. She knows nobody on the project, holds
  none of its credentials, and has no Rust compiler. The README gives her one line to paste: it
  downloads and runs setup.sh, which copies the project, prepares the web app and starts it. The app
  shows real articles from doorway-alpha.elohim.host, the project's public test site, so she sees
  something true, not a sample.

  Seeing the app is half of it. The day this story was written, a clean Ubuntu machine showed the app
  but could give nothing back. Committing needed a small system package that nobody had named. The
  project's check, "just gate", needed a Rust compiler to judge a change to a web page. Pushing to her
  own fork needed the source of a second, private repository that no outsider can get. The last
  scenario is that journey with those three walls gone.

  Scenario: One command shows Dana the running app
    Given Dana's laptop has none of the project's tools or credentials
    When she pastes the README's setup line into a terminal
    Then the app's landing page opens at an address on her own laptop
    And the page shows articles read from the project's public test site
    And setup did not ask her for an administrator password, an account or a token
    And other people on the same Wi-Fi cannot open her unfinished copy

  Scenario: Setting up again keeps Dana's work and repeats nothing needlessly
    Given Dana has set up the project, edited a file and stopped the app
    When she runs setup.sh again inside her copy
    Then the app starts without downloading or rebuilding what has not changed
    And her edited file is as she left it

  Scenario: Dana changes a sentence on the page and offers the change back
    Given Dana has set up the project
    And she has made her own fork of the public repository on GitHub
    When she changes a sentence on the landing page
    Then her open page shows the new sentence
    When she commits the change
    Then the commit succeeds with only the tools setup gave her or named
    When she runs "just gate"
    Then the check judges her change without asking her to install a compiler
    And it names anything it could not check on her laptop and says the project's own machines will check it
    When she pushes the change to her fork
    Then the push succeeds without the source of any private repository
    And she can open a pull request from her fork to the project
