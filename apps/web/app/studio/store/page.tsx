import { currentAccount } from "../../session";
import "../../../styles/store.css";
import StoreStudio from "./store-studio";

export default async function Page() {
  // The Studio layout has already sent signed-out visitors to log in.
  const account = await currentAccount();
  return <StoreStudio username={account?.username ?? ""} />;
}
