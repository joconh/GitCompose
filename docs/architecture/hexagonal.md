# Target architecture

Dependencies point inwards only. Outer layers implement interfaces (ports)
owned by inner layers.

## Backend (`backend/`, Rust)

| Crate         | Contents                             | May depend on          |
|---------------|--------------------------------------|------------------------|
| `domain`      | Business rules, no I/O               | nothing in the project |
| `application` | Use cases and port traits            | `domain`               |
| `adapters`    | HTTP/WebSocket, Docker, Git, CLIs    | `application`, `domain`|
| `server`      | Configuration and wiring             | all                    |

## Frontend (`frontend/src/`, TypeScript + Vue)

| Folder        | Contents                          | Must not import                 |
|---------------|-----------------------------------|---------------------------------|
| `domain`      | Types and pure rules              | other layers, Vue, axios        |
| `application` | Ports and use cases               | `adapters`, `ui`, Vue, axios    |
| `adapters`    | HTTP and WebSocket implementations| `ui`                            |
| `ui`          | Components, views, stores         | `adapters`, axios               |
| `main.ts`     | Composition root                  | -                               |

`npm run lint` enforces the frontend rules; crate dependencies enforce the backend ones.

## Way of working

Test first: write a failing test, make it pass, then refactor.
