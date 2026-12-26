import { router } from "expo-router";
import { MySubscriptions } from "../src/subscriptions";
import { HeaderBar, Page } from "../src/ui";
import { BuyValor } from "../src/valor";

/** Your Valor, the store's Valor packs and your subscriptions, from the Account tab. */
export default function WalletScreen() {
  return (
    <Page header={<HeaderBar title="Wallet" onBack={() => router.back()} />}>
      <MySubscriptions />
      <BuyValor />
    </Page>
  );
}
