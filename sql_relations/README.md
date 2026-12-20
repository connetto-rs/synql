# SQL Relations

**SQL Relations** provides semantic abstractions over SQL foreign key relationships, extending the schema introspection capabilities of [sql-traits](https://github.com/connetto-rs/sql-traits). It focuses on identifying and categorizing "Same As" relationships—where data in one table is semantically equivalent to data in another—enabling the modeling of complex schema patterns like inheritance and triangulation.

## Core Concepts

**Note**: The terms "Vertical", "Horizontal", and "Triangular" Same As are introduced by this library to describe specific topological patterns in the schema graph. They are **not standard SQL terminology**, but rather descriptive labels for semantic relationships inferred from foreign keys.

The crate specializes the **Same As** relationship into three categories:

### 1. Vertical Same As

Use cases: **Propagating Values Up the Hierarchy**, **Shared Fields in Inheritance**.

Describes the semantic equivalence between a **Column** in a child table and a **Column** in an ancestor table (other than the Primary Key).

This relies on an underlying **Extension** relationship (where the Child's Primary Key references the Ancestor's Primary Key), but "Vertical Same As" specifically refers to the mapping of additional fields.
**Motivation**: It is generally not desirable to duplicate values across tables. The primary reason for redounding these columns (and bounding them to be equal) is to enable **Complex Triangular Foreign Key Relationships**. By duplicating a specific column in the child table, it becomes available to form part of a composite foreign key constraint that wouldn't be possible otherwise.

* **Constraint**: The Child Column must implicitly or explicitly reference the Ancestor Column through the extension relationship.
* **Example**: `Dog.dog_name` is same-as `Animal.name`.
* **Implication**: The value of `dog_name` on a `Dog` row is identical to the value of `name` on the corresponding `Animal` row.

```mermaid
erDiagram
    ANIMAL {
        int id PK
        string name
    }
    DOG {
        int id PK,FK
        string dog_name
    }
    DOG |o..|| ANIMAL : "Extension (id -> id)"
    DOG |o..|| ANIMAL : "Vertical Same As (dog_name -> name)"
```

### 2. Horizontal Same As

Use cases: **Data Mirroring**, **Denormalization**.

Describes a relationship between two tables that are not in a direct extension line but share semantically identical data. This represents a "Same As" equivalence across the breadth of the schema.

* **Example**: `Order.customer_id` references `Customer.id`.
* **Implication**: The `customer_id` in `Order` is semantically equivalent to the `id` in `Customer`.

```mermaid
erDiagram
    BROTHER {
        int id PK
        string brother_name
    }
    CHILD {
        int id PK
        int brother_id FK
        string child_name
    }
    CHILD }o..|| BROTHER : "Horizontal Same As (child_name -> brother_name)"
```

### 3. Triangular Same As

Use cases: **Complex Ownership**, **Junction Tables**, **Diamond Dependencies**.

Describes a relationship involving three entities forming a triangle. This happens when:

* Table `A` extends Ancestor `C` (Vertical).
* Table `A` also references Table `B` (Horizontal).
* Table `B` also references Ancestor `C`.

This topology creates a "triangular" constraint where the path from `A` to `C` can be traversed directly (vertical extension) or indirectly (via `B`).

* **Mandatory Triangular**: The indirect path *must* point to the same ancestor record as the direct path.
* **Discretionary Triangular**: The indirect path *may* point to a different record (or is independent).

```mermaid
erDiagram
    GRANDPARENT {
        int id PK
    }
    SIBLING {
        int id PK
        int grandparent_id FK
    }
    CHILD {
        int id PK,FK
        int sibling_id FK
    }
    
    CHILD |o..|| PARENT : "Vertical Extension (id->id)"
    PARENT |o..|| GRANDPARENT : "Vertical Extension (id->id)"
    SIBLING }o..|| GRANDPARENT : "Reference (grandparent_id->id)"
    CHILD }o..|| SIBLING : "Triangular Same As (child->sibling->grandparent == child->parent->grandparent)"
```

## Dependencies

* **[sql-traits](https://github.com/connetto-rs/sql-traits)**: Provides the fundamental database introspection traits (`TableLike`, `ForeignKeyLike`, etc.) that this crate extends with semantic logic.

## Usage

This crate is a core component of [SynQL](https://github.com/connetto-rs/synql), used to generate type-safe Rust comparisons and builder patterns that respect these semantic relationships.

```toml
[dependencies]
sql_relations = { git = "https://github.com/connetto-rs/synql" }
```
