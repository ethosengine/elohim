@e2e @deployment @browser-only @epic:elohim-public-observer-epic
Feature: Staging Site Validation
  As the steward of the staging site
  I want to see that its front page opens for a visitor and names the build it runs
  So that a front page that does not open is noticed on staging

  The staging site is the app that doorway "alpha" serves; a doorway is the web address through
  which people reach the network. The visitor has no account, because the front page has to open
  for somebody who has never signed in. In the steps, "I" is that visitor.

  The footer names the build by its commit hash. Nothing here compares that hash with the commit
  that was last deployed, so an old build still passes. Nothing here covers signing in or any page
  past the front page, and a failure does not by itself stop a production deployment.

  Background:
    Given doorway "alpha" is healthy at env "E2E_DOORWAY_ALPHA"

  @act:i
  Scenario: Staging site loads successfully
    Given a visitor without an account has a browser for doorway "alpha"
    And I navigate to the staging site
    When the page loads
    Then the site should be accessible
    And the page should display the main content

  @act:i
  Scenario: Essential page elements are present
    Given a visitor without an account has a browser for doorway "alpha"
    And I navigate to the staging site
    When the page loads
    Then the page title should contain "elohim.host"
    And the hero section should be displayed
    And the footer should be present

  @act:ii
  Scenario: The footer names the build
    Given a visitor without an account has a browser for doorway "alpha"
    And I navigate to the staging site
    When the page loads
    Then the footer should show the commit hash of its build
