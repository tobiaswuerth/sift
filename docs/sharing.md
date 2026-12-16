# Collections on other machines

Each machine keeps its own home and collections. A machine can share some of its collections with others, and a
machine connected to it searches them together with its own: one search, one ranking, every hit named by the machine
it lies on.

## Setting up

1. On the machine whose collections are to be searched, share them and let its home process answer other machines
   (port 8767, `--share-port N` for another):

   ```bash
   sift share notes papers
   sift serve --host 0.0.0.0
   ```

   `--host` names the address to answer on, such as the address in your own network; `0.0.0.0` answers on every one.
   It prints a line such as `run  sift connect NAME https://<key>@laptop:8767`. `sift unshare NAME ...` stops sharing
   a collection; `sift status` shows which are shared.

2. On each machine that searches them, connect under a name of your choice:

   ```bash
   sift connect laptop https://<key>@laptop:8767
   ```

   sift asks the other machine what it shares before it keeps the connection, and refuses an address that does not
   answer or a key it does not take. `sift status` lists each connected machine's collections as `laptop:notes`, or
   why it could not ask; `sift disconnect laptop` drops the connection.

3. Let the port through the firewall, from your own network only, as for [a worker](worker.md#setting-up), with port
   8767.

## What it does

- `search`, `vsearch` and `query` ask every connected machine at once for the passages its shared and active
  collections hold that fit the question, and rank them together with this machine's. `--collection laptop:notes`
  searches that collection alone; several names may mix machines. A search gives each machine its `--budget`, or 25
  seconds without one, so a slow machine sends the best it has found in time, and gives a machine up once it has not
  answered within that budget and 5 seconds more, connecting included, as `similar` and `mentions` of a note on
  another machine do. `get` and the listing of what a machine shares wait 30 seconds in all.
- `sift serve` pings each connected machine, and its `SIFT_WORKER`, every 10 seconds, giving each ping 5 seconds. One
  that has not answered the last 2 pings is left out of searches, `get` and `status` at once, with a notice that says
  so, rather than waited for; work for a worker in that state fails at once, and a search, `get` or task already
  waiting on it is given up within a second. One answered ping is enough to ask it again, and `sift connect` asks a
  machine whatever its pings said, and starts its pings over once it answers. A home answers a ping without queueing
  it behind its searches, and a ping does not count as activity, so a home that is only pinged still rests its models
  and leaves when idle. A machine on a sift older than 3.2 answers that it knows no ping: it counts as answering and
  is not pinged again while it stays connected. A command run without a home process asks each machine as it goes,
  bounded by the waits above.
- Each machine searches its own stores with its own index, and the asking machine ranks where its own models run: on
  this machine, or on its `SIFT_WORKER`. A hybrid search reranks every candidate, wherever it was found, with this
  machine's reranker. A semantic search takes another machine's cosines as they are when both embed with the same
  model, and else scores its passages anew with this machine's model. A keyword search ranks by each machine's own
  scores, which weigh rare words by that machine's collections.
- `get laptop:notes/a.md` reads a document there, and `similar`, `links` and `mentions` of it are found there, on
  that machine's own vectors and links. Of a collection deactivated here they are refused, as for one of this
  machine's own, and what they find in one is left out. A machine on a sift older than 3.6 refuses them.
  `browse` reads this machine's collections alone, and says so for another machine's ids.
- Agents see what connected machines share: the MCP tool `collections` lists each collection as `laptop:notes`,
  with its documents, passages, front matter fields and links, or why its machine did not answer, and takes such
  names; the instructions agents get at the start name them too.
- `sift deactivate laptop:notes` leaves that collection out of searches here, as for one of this machine's own;
  `sift activate` takes it in again. Both ask that machine whether it shares the collection, so a misspelt name is
  refused. A machine whose collections are all deactivated is still asked; `sift disconnect` stops that.
- A machine that does not answer leaves its collections out with a notice (`machine_unavailable`), and the search
  answers with the rest. A machine answering others never asks its own connections in turn.
- Agents see only what they may: a search an agent asks asks the other machine for what it lets agents see
  (`sift add --no-agents` keeps a collection from them, on every machine).
- Both machines need the same major version of sift; sift refuses another and says which runs where.

## Security

Searches and documents travel over HTTPS. On the first `sift serve --host` the home makes a certificate (EC P-256)
and an access token of 256 random bits, kept in `SIFT_HOME/sharing` (readable by you only); the key it prints holds
the token and the certificate's SHA-256 fingerprint. A connected machine checks the certificate against that
fingerprint before sending anything, and the home answers only requests carrying the token, and only with the
collections it shares: it answers `get` and the passages a search asks for, never a change. Connections are limited
and timed as on the home process's own port.

Keep the key private, like a password. A machine holding it reads every collection you share, and says itself
whether a person or an agent asks: sift on the other machine keeps collections added with `--no-agents` from its
agents, but the key does not stop a program of its own from asking as a person. To make a new key,
stop the home process, delete the `sharing` folder and start it again; machines with the old key are then refused
until connected anew.
