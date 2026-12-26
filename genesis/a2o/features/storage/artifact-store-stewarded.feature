@act:i @concern:artifact-store-stewarded @custody-rehearsal
Feature: Matthew can lend storage without lending his authority
  Matthew sponsors a storage worker. In this local rehearsal a pantry is a
  directory that checks the contents of a file before serving it. A stocked
  file carries a promise to keep it available. A developer's temporary copy
  carries no such promise. The file is Jenkins' archived build graph for run
  1903, which records the successful edge build 1483.

  Scenario: A developer still gets the graph after the source goes offline
    Given the isolated build graph rehearsal
    When the source goes offline before the developer requests the graph
    Then the developer draws the exact graph from the stocked pantry alone
    And the developer's copy earns no custody and the worker earns no build verdict

  Scenario: The storage worker checks permission for each operation
    Given the isolated build graph rehearsal
    When the worker checks a missing grant, a withdrawn provider grant and a stranger's request
    Then the worker refuses all three operations

  Scenario: New work yields to an existing promise
    Given the isolated build graph rehearsal
    When the next deposit would exceed the provider's storage allowance
    Then storage pressure stops new deposits while the existing graph remains readable
